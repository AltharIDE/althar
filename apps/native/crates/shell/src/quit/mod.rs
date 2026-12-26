//! Quitting with work under way says what it will stop and asks (apps/desktop/src/main/quit/): the runtime counts the
//! leads and reviews in a turn, the runs going, what agents left running and the terminals running something, and the
//! window asks the person to quit, to keep it all working in the background (where the edge keeps Althar in reach), or
//! to carry on. A Quit asked again while the question is open is their yes. With nothing at work it quits as it always
//! did. Keeping it working in the background is remembered (`keepWorkingOnClose`): closing the last window then doesn't
//! quit, even after reopening it.
//!
//! Off a Mac, where Althar is in the system tray, closing its last window leaves it there, with its work: the first
//! time, a notification says where it went, once for the profile (`inTraySaid`). Where the desktop shows no tray,
//! closing the last window quits, through the same question.
//!
//! The question and the windows are the app's ([`QuitHooks`]); what is asked, when, and what each answer does is here,
//! on a thread of its own, so the window never waits for the runtime's count.

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::diagnostics::logs::MainLog;
use crate::preferences::Preferences;
use crate::preferences::claim::ClaimOnce;

/// What Quit would stop, as the runtime counts it (`Host.work`): counts alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Work {
    /// Leads in a turn.
    pub leads: u64,
    /// Reviewers in a turn.
    pub reviews: u64,
    /// Project runs still going.
    pub runs: u64,
    /// What agents left running in the background, such as a dev server.
    pub left: u64,
    /// Terminals running something in front of their shell.
    pub terminals: u64,
}

/// The runtime's answer as work; none where it is anything else: each a whole number, none below nothing.
pub fn work_in(value: &Value) -> Option<Work> {
    let count = |name: &str| {
        let number = value.get(name)?;
        number.as_u64().or_else(|| {
            number
                .as_f64()
                .filter(|n| n.fract() == 0.0 && *n >= 0.0)
                .map(|n| n as u64)
        })
    };
    Some(Work {
        leads: count("leads")?,
        reviews: count("reviews")?,
        runs: count("runs")?,
        left: count("left")?,
        terminals: count("terminals")?,
    })
}

/// Nothing would stop, so Quit has nothing to ask.
pub fn idle(work: &Work) -> bool {
    work.leads + work.reviews + work.runs + work.left + work.terminals == 0
}

/// What the person answers: quit and stop the work, keep it working with the windows closed, or carry on as they were.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuitAnswer {
    Quit,
    Background,
    Cancel,
}

impl QuitAnswer {
    /// An answer as the window sends it; anything else is a Cancel.
    pub fn of(said: &str) -> QuitAnswer {
        match said {
            "quit" => QuitAnswer::Quit,
            "background" => QuitAnswer::Background,
            _ => QuitAnswer::Cancel,
        }
    }
}

/// What the window asks the person: the work, whether keeping it working is on offer, and the update that waits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct QuitQuestion {
    pub work: Work,
    pub background: bool,
    pub update: Option<String>,
}

/// What closing Althar's last window does. On a Mac, nothing: the runtime and its work carry on, as Mac apps do.
/// Elsewhere it leaves Althar in the system tray where the system shows one, carries on where the person chose to keep
/// working in the background, and otherwise quits, asking first while work runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LastClosed {
    Stay,
    Tray,
    Quit,
}

pub fn last_closed_does(mac: bool, tray: bool, keeping_on: bool) -> LastClosed {
    if mac {
        LastClosed::Stay
    } else if tray {
        LastClosed::Tray
    } else if keeping_on {
        LastClosed::Stay
    } else {
        LastClosed::Quit
    }
}

/// Where the edge shows, once it is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edge {
    /// In the system tray, with Althar's mark.
    pub tray: bool,
    /// Round the notch, on a Mac that has one.
    pub notch_island: bool,
}

/// How long Quit waits for the runtime's count before asking without it.
pub const QUIT_ASK_WAIT: Duration = Duration::from_secs(4);
/// How soon a runtime that can't tell yet is asked again.
const ASK_AGAIN: Duration = Duration::from_millis(100);

/// What quitting needs of the app around it: the runtime's count, the edge, and its windows.
pub trait QuitHooks: Send + Sync {
    /// What the runtime counts at work, waiting at most `wait`; none where it doesn't answer in time.
    fn ask_work(&self, wait: Duration) -> Option<Value>;
    /// The runtime that runs now, by its process: none, as one gone has nothing at work.
    fn runtime(&self) -> Option<u32>;
    /// Whether it couldn't open the store: it runs, and nothing of the person's runs in it, nor will.
    fn unopened(&self) -> bool;
    /// Where the edge shows; none until it is drawn.
    fn edge(&self) -> Option<Edge>;
    /// The version of the update that waits to install, which quitting installs.
    fn update(&self) -> Option<String>;
    /// Brings a window forward and asks it the question; its answer goes to `answered`, once. The window closing is a
    /// Cancel.
    fn ask_in_window(&self, question: &QuitQuestion, answered: Box<dyn FnOnce(QuitAnswer) + Send>);
    /// The question is over, however it was answered: the window puts it away.
    fn asked(&self);
    fn window_count(&self) -> usize;
    fn bring_forward(&self);
    fn close_windows(&self);
    /// Quits the app now.
    fn quit(&self);
    /// Althar goes on, its question answered with anything but Quit: a system that asked it to end (a Mac's Dock, a
    /// logout, a shutdown) waits for no more.
    fn stays(&self);
    /// Althar is quitting: its windows closing is not the person closing them.
    fn quitting(&self) -> bool;
    /// Says, quietly, that Althar is in the tray; pressed, the window comes forward.
    fn say_in_tray(&self, title: &str, body: &str);
}

/// Test hooks: the end-to-end tests quit without asking (`ALTHAR_QUIT_WITHOUT_ASKING=1`), unless a spec of Quit's own
/// makes the runtime give no answer (`ALTHAR_QUIT_UNANSWERED=1`), which waiting out the time would only make slow.
#[derive(Clone, Copy, Debug, Default)]
pub struct QuitTesting {
    pub without_asking: bool,
    pub unanswered: bool,
    /// How long the runtime's count is waited for, in place of [`QUIT_ASK_WAIT`].
    pub wait: Option<Duration>,
}

impl QuitTesting {
    /// As the environment says, where the build honours test hooks.
    pub fn from_env(hooks: bool) -> QuitTesting {
        let on = |name: &str| hooks && std::env::var(name).is_ok_and(|value| value == "1");
        QuitTesting {
            without_asking: on("ALTHAR_QUIT_WITHOUT_ASKING"),
            unanswered: on("ALTHAR_QUIT_UNANSWERED"),
            wait: None,
        }
    }
}

#[derive(Default)]
struct State {
    /// The person has said Quit, or nothing is at work: the runtime may be asked to stop.
    confirmed: bool,
    /// Quit asked and waits on the person: another Quit meanwhile is their yes.
    asking: Option<Sender<QuitAnswer>>,
    /// The question is in a window: that window closing is a Cancel.
    in_window: bool,
}

/// Quitting, as the app asks it.
#[derive(Clone)]
pub struct Quitting {
    hooks: Arc<dyn QuitHooks>,
    preferences: Arc<Preferences>,
    log: MainLog,
    testing: QuitTesting,
    state: Arc<Mutex<State>>,
    in_tray: Arc<ClaimOnce>,
}

impl Quitting {
    pub fn new(
        hooks: Arc<dyn QuitHooks>,
        preferences: Arc<Preferences>,
        log: MainLog,
        testing: QuitTesting,
    ) -> Quitting {
        Quitting {
            hooks,
            preferences,
            log,
            testing,
            state: Arc::default(),
            in_tray: Arc::new(ClaimOnce::default()),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Whether the runtime may be asked to stop as Althar quits: the person said so, or nothing was at work.
    pub fn confirmed(&self) -> bool {
        self.state().confirmed || self.testing.without_asking
    }

    /// Asks the person what to do with the work under way, and does it, on a thread of its own; a Quit again while it
    /// asks is their yes.
    pub fn ask(&self) {
        let answered = {
            let mut state = self.state();
            if let Some(settle) = state.asking.as_ref() {
                let _ = settle.send(QuitAnswer::Quit);
                return;
            }
            let (settle, answered) = mpsc::channel();
            state.asking = Some(settle);
            answered
        };
        let this = self.clone();
        let _ = thread::Builder::new()
            .name("althar-quit".into())
            .spawn(move || {
                this.asking(answered);
                this.state().asking = None;
            });
    }

    fn asking(&self, answered: mpsc::Receiver<QuitAnswer>) {
        let hooks = &self.hooks;
        let work = self.work_now();
        // A runtime that is gone, or couldn't open the store, has nothing at work, and the screen that says so has no
        // place for a question; one that doesn't answer may have, so the question is asked without counts.
        let unknown = work.is_none() && hooks.runtime().is_some() && !hooks.unopened();
        let mut background = false;
        let answer = if let Ok(early) = answered.try_recv() {
            early
        } else if !unknown && work.as_ref().is_none_or(idle) {
            QuitAnswer::Quit
        } else {
            // Whether the edge keeps Althar in reach with its windows closed: round the notch, or in a tray.
            background = hooks
                .edge()
                .is_some_and(|edge| edge.notch_island || edge.tray);
            let question = QuitQuestion {
                work: work.unwrap_or_default(),
                background,
                update: hooks.update(),
            };
            let settle = {
                let mut state = self.state();
                state.in_window = true;
                state.asking.clone()
            };
            hooks.ask_in_window(
                &question,
                Box::new(move |answer| {
                    if let Some(settle) = settle {
                        let _ = settle.send(answer);
                    }
                }),
            );
            let answer = answered.recv().unwrap_or(QuitAnswer::Cancel);
            self.state().in_window = false;
            hooks.asked();
            answer
        };
        match answer {
            QuitAnswer::Quit => {
                self.remember(false);
                self.state().confirmed = true;
                hooks.quit();
            }
            QuitAnswer::Background => {
                hooks.stays();
                // Held before the windows close, as the last to close asks it.
                (self.preferences).hold(|now| now.keep_working_on_close = true);
                hooks.close_windows();
                self.remember(true);
            }
            QuitAnswer::Cancel => {
                hooks.stays();
                // The window that asked was closed, which is a Cancel; with no tray either, Althar would be left
                // with nothing to see.
                if hooks.window_count() == 0 && !cfg!(target_os = "macos") && !background {
                    hooks.bring_forward();
                }
            }
        }
    }

    /// What is at work, by the runtime's count; none where it doesn't answer in [`QUIT_ASK_WAIT`].
    ///
    /// A system that ends the session ends the runtime and Althar in one, with nobody there for a question: the runtime
    /// goes as it is asked, or another has just started in its place and says at once that it can't tell yet. So one that
    /// says so is asked again until its time is up, and one that went is asked for by the one after it.
    fn work_now(&self) -> Option<Work> {
        if self.testing.unanswered {
            return None;
        }
        let hooks = &self.hooks;
        let wait = self.testing.wait.unwrap_or(QUIT_ASK_WAIT);
        let within = |wait: Duration| {
            let until = Instant::now() + wait;
            loop {
                let left = until.saturating_duration_since(Instant::now());
                let work = hooks.ask_work(left).as_ref().and_then(work_in);
                let over = hooks.runtime().is_none() || hooks.unopened();
                if work.is_some() || over || Instant::now() >= until {
                    return work;
                }
                thread::sleep(ASK_AGAIN);
            }
        };
        let runtime = hooks.runtime();
        let work = within(wait);
        if work.is_none() && hooks.runtime() != runtime {
            return within(wait);
        }
        work
    }

    /// Keeps the close choice in the profile.
    fn remember(&self, keep_working: bool) {
        if let Err(error) = self
            .preferences
            .keep("keepWorkingOnClose", json!(keep_working))
        {
            self.log.error(
                "Could not remember the close choice",
                &[("error", error.to_string().into())],
            );
        }
    }

    /// Althar's window closed: with Quit's question in it, that is a Cancel. Whether it was.
    pub fn window_closed(&self) -> bool {
        let state = self.state();
        let asked = state.asking.as_ref().filter(|_| state.in_window);
        asked.is_some_and(|settle| settle.send(QuitAnswer::Cancel).is_ok())
    }

    /// Off a Mac, closing Althar's last window leaves it in the system tray, saying so the first time, where the
    /// system shows one; elsewhere it quits, unless the person chose to keep working in the background.
    pub fn last_closed(&self) {
        if cfg!(target_os = "macos") || self.hooks.quitting() {
            return;
        }
        // A window opened meanwhile, or Althar began quitting: closing it has nothing more to do.
        if self.hooks.window_count() > 0 {
            return;
        }
        let tray = self.hooks.edge().is_some_and(|edge| edge.tray);
        let keeping_on = self.preferences.now().keep_working_on_close;
        match last_closed_does(false, tray, keeping_on) {
            LastClosed::Tray => self.say_in_tray(),
            // The last window closing, and the last of the app's windows, are two requests for one quit: not the
            // person saying yes to the question the first one asks.
            LastClosed::Quit if self.state().asking.is_none() => self.ask(),
            _ => {}
        }
    }

    /// Says, the first time for the profile, that Althar is in the tray.
    fn say_in_tray(&self) {
        let preferences = self.preferences.clone();
        let claimed = self.in_tray.claim(
            || preferences.now().in_tray_said,
            || {
                let _ = preferences.keep("inTraySaid", json!(true));
            },
        );
        if claimed {
            let said = &althar_words::words().main.app.quit.in_tray;
            self.hooks.say_in_tray(said.title, said.body);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn reads_the_runtime_s_count_as_whole_numbers_alone() {
        let work = json!({ "leads": 1, "reviews": 0, "runs": 2, "left": 0, "terminals": 1 });
        assert_eq!(
            work_in(&work),
            Some(Work {
                leads: 1,
                reviews: 0,
                runs: 2,
                left: 0,
                terminals: 1
            })
        );
        assert!(!idle(&work_in(&work).unwrap()));
        assert_eq!(
            work_in(&json!({ "leads": 1.5, "reviews": 0, "runs": 0, "left": 0, "terminals": 0 })),
            None
        );
        assert_eq!(
            work_in(&json!({ "leads": -1, "reviews": 0, "runs": 0, "left": 0, "terminals": 0 })),
            None
        );
        assert_eq!(
            work_in(&json!({ "leads": 0, "reviews": 0, "runs": 0, "left": 0 })),
            None
        );
        assert_eq!(work_in(&Value::Null), None);
        assert!(idle(&Work::default()));
        assert_eq!(QuitAnswer::of("background"), QuitAnswer::Background);
        assert_eq!(QuitAnswer::of("later"), QuitAnswer::Cancel);
    }

    #[test]
    fn closing_the_last_window_stays_on_a_mac_goes_to_the_tray_where_there_is_one_and_else_quits_unless_kept_on()
     {
        assert_eq!(last_closed_does(true, false, false), LastClosed::Stay);
        assert_eq!(last_closed_does(false, true, false), LastClosed::Tray);
        assert_eq!(last_closed_does(false, false, true), LastClosed::Stay);
        assert_eq!(last_closed_does(false, false, false), LastClosed::Quit);
    }

    /// The app as a test has it: the runtime's count, the window's answer, and what was done.
    #[derive(Default)]
    struct App {
        work: Mutex<Option<Value>>,
        answer: Mutex<Option<QuitAnswer>>,
        asked: Mutex<Vec<QuitQuestion>>,
        quit: AtomicBool,
        closed: AtomicBool,
        tray: AtomicBool,
        stays: AtomicUsize,
        said_in_tray: AtomicUsize,
        done: Mutex<Option<Sender<()>>>,
        /// The runtime goes as it is asked, and another starts.
        goes: AtomicBool,
        unopened: AtomicBool,
        runtimes: AtomicU32,
    }

    impl App {
        fn done(&self) {
            if let Some(done) = self.done.lock().unwrap().as_ref() {
                let _ = done.send(());
            }
        }
    }

    impl QuitHooks for App {
        fn ask_work(&self, _wait: Duration) -> Option<Value> {
            if self.goes.swap(false, Ordering::SeqCst) {
                self.runtimes.fetch_add(1, Ordering::SeqCst);
                return None;
            }
            self.work.lock().unwrap().clone()
        }
        fn runtime(&self) -> Option<u32> {
            Some(self.runtimes.load(Ordering::SeqCst))
        }
        fn unopened(&self) -> bool {
            self.unopened.load(Ordering::SeqCst)
        }
        fn edge(&self) -> Option<Edge> {
            Some(Edge {
                tray: self.tray.load(Ordering::SeqCst),
                notch_island: false,
            })
        }
        fn update(&self) -> Option<String> {
            Some("1.2.0".into())
        }
        fn ask_in_window(
            &self,
            question: &QuitQuestion,
            answered: Box<dyn FnOnce(QuitAnswer) + Send>,
        ) {
            self.asked.lock().unwrap().push(question.clone());
            if let Some(answer) = *self.answer.lock().unwrap() {
                answered(answer);
            }
        }
        fn asked(&self) {}
        fn window_count(&self) -> usize {
            0
        }
        fn bring_forward(&self) {
            self.done();
        }
        fn close_windows(&self) {
            self.closed.store(true, Ordering::SeqCst);
        }
        fn quit(&self) {
            self.quit.store(true, Ordering::SeqCst);
            self.done();
        }
        fn stays(&self) {
            self.stays.fetch_add(1, Ordering::SeqCst);
        }
        fn quitting(&self) -> bool {
            false
        }
        fn say_in_tray(&self, _title: &str, _body: &str) {
            self.said_in_tray.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn quitting_for(
        app: &Arc<App>,
    ) -> (
        Quitting,
        Arc<Preferences>,
        tempfile::TempDir,
        mpsc::Receiver<()>,
    ) {
        let profile = tempfile::tempdir().unwrap();
        let folder = profile.path().to_owned();
        let preferences = Preferences::read(move || folder.clone());
        let (done, finished) = mpsc::channel();
        *app.done.lock().unwrap() = Some(done);
        let log = MainLog::open(&profile.path().join("logs"));
        (
            Quitting::new(
                app.clone(),
                preferences.clone(),
                log,
                QuitTesting {
                    wait: Some(Duration::from_millis(300)),
                    ..QuitTesting::default()
                },
            ),
            preferences,
            profile,
            finished,
        )
    }

    #[test]
    fn quits_at_once_with_nothing_at_work_and_asks_with_the_counts_while_work_runs() {
        let app = Arc::new(App::default());
        *app.work.lock().unwrap() =
            Some(json!({ "leads": 0, "reviews": 0, "runs": 0, "left": 0, "terminals": 0 }));
        let (quitting, _, _profile, finished) = quitting_for(&app);
        quitting.ask();
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(app.quit.load(Ordering::SeqCst) && quitting.confirmed());
        assert!(app.asked.lock().unwrap().is_empty());

        let app = Arc::new(App::default());
        *app.work.lock().unwrap() =
            Some(json!({ "leads": 2, "reviews": 0, "runs": 0, "left": 1, "terminals": 0 }));
        *app.answer.lock().unwrap() = Some(QuitAnswer::Quit);
        let (quitting, preferences, _profile, finished) = quitting_for(&app);
        quitting.ask();
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
        let asked = app.asked.lock().unwrap().clone();
        assert_eq!(
            asked[0].work,
            Work {
                leads: 2,
                left: 1,
                ..Work::default()
            }
        );
        assert_eq!(asked[0].update.as_deref(), Some("1.2.0"));
        assert!(!preferences.now().keep_working_on_close);
    }

    #[test]
    fn a_runtime_that_goes_as_it_is_asked_is_asked_again_as_the_one_in_its_place() {
        let app = Arc::new(App::default());
        app.goes.store(true, Ordering::SeqCst);
        *app.work.lock().unwrap() =
            Some(json!({ "leads": 0, "reviews": 0, "runs": 0, "left": 0, "terminals": 0 }));
        let (quitting, _, _profile, finished) = quitting_for(&app);
        quitting.ask();
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(app.quit.load(Ordering::SeqCst));
        assert!(app.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn quits_at_once_where_the_store_couldn_t_be_opened_as_its_screen_has_no_place_for_a_question()
    {
        let app = Arc::new(App::default());
        app.unopened.store(true, Ordering::SeqCst);
        let (quitting, _, _profile, finished) = quitting_for(&app);
        quitting.ask();
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(app.quit.load(Ordering::SeqCst));
        assert!(app.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn asks_without_counts_where_the_runtime_doesn_t_answer_and_remembers_working_in_the_background()
     {
        let app = Arc::new(App::default());
        app.tray.store(true, Ordering::SeqCst);
        *app.answer.lock().unwrap() = Some(QuitAnswer::Background);
        let (quitting, preferences, profile, _finished) = quitting_for(&app);
        quitting.ask();
        // The file is written last, after what is held in memory has changed.
        let file = profile.path().join("desktop.json");
        for _ in 0..500 {
            if app.closed.load(Ordering::SeqCst) && file.exists() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let asked = app.asked.lock().unwrap().clone();
        assert_eq!(
            asked[0],
            QuitQuestion {
                work: Work::default(),
                background: true,
                update: Some("1.2.0".into())
            }
        );
        assert!(app.closed.load(Ordering::SeqCst) && !app.quit.load(Ordering::SeqCst));
        assert!(preferences.now().keep_working_on_close);
        let kept = std::fs::read_to_string(file).unwrap();
        assert!(kept.contains("\"keepWorkingOnClose\": true"), "{kept}");
    }

    #[test]
    fn the_window_that_asks_closing_is_a_cancel_which_brings_one_back_where_nothing_else_keeps_althar_in_reach()
     {
        let app = Arc::new(App::default());
        *app.work.lock().unwrap() =
            Some(json!({ "leads": 1, "reviews": 0, "runs": 0, "left": 0, "terminals": 0 }));
        let (quitting, _, _profile, finished) = quitting_for(&app);
        assert!(!quitting.window_closed());
        quitting.ask();
        for _ in 0..500 {
            if !app.asked.lock().unwrap().is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(quitting.window_closed());
        // On a Mac, Althar goes on with no window: nothing comes forward.
        if !cfg!(target_os = "macos") {
            finished.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        assert!(!app.quit.load(Ordering::SeqCst) && !quitting.confirmed());
    }

    #[test]
    fn a_system_that_waits_is_told_althar_stays_unless_the_person_says_quit() {
        for (answer, stays) in [
            (QuitAnswer::Cancel, 1),
            (QuitAnswer::Background, 1),
            (QuitAnswer::Quit, 0),
        ] {
            let app = Arc::new(App::default());
            // With a tray, a Cancel brings nothing forward.
            app.tray.store(true, Ordering::SeqCst);
            *app.answer.lock().unwrap() = Some(answer);
            *app.work.lock().unwrap() =
                Some(json!({ "leads": 1, "reviews": 0, "runs": 0, "left": 0, "terminals": 0 }));
            let (quitting, _, _profile, _finished) = quitting_for(&app);
            quitting.ask();
            for _ in 0..500 {
                if quitting.state().asking.is_none() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(app.stays.load(Ordering::SeqCst), stays, "{answer:?}");
            assert_eq!(app.quit.load(Ordering::SeqCst), stays == 0, "{answer:?}");
        }
    }

    #[test]
    fn closing_the_last_window_heeds_what_settings_says_now() {
        if cfg!(target_os = "macos") {
            return;
        }
        let app = Arc::new(App::default());
        *app.work.lock().unwrap() =
            Some(json!({ "leads": 0, "reviews": 0, "runs": 0, "left": 0, "terminals": 0 }));
        let (quitting, preferences, _profile, finished) = quitting_for(&app);
        preferences.set("keepWorkingOnClose", json!(true)).unwrap();
        quitting.last_closed();
        assert!(quitting.state().asking.is_none());
        assert!(
            (finished.recv_timeout(Duration::from_millis(300))).is_err()
                && !app.quit.load(Ordering::SeqCst)
        );
        preferences.set("keepWorkingOnClose", json!(false)).unwrap();
        quitting.last_closed();
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(app.quit.load(Ordering::SeqCst));
    }

    #[test]
    fn says_once_for_the_profile_that_althar_is_in_the_tray() {
        if cfg!(target_os = "macos") {
            return;
        }
        let app = Arc::new(App::default());
        app.tray.store(true, Ordering::SeqCst);
        let (quitting, preferences, _profile, _finished) = quitting_for(&app);
        quitting.last_closed();
        quitting.last_closed();
        assert_eq!(app.said_in_tray.load(Ordering::SeqCst), 1);
        assert!(preferences.now().in_tray_said);
    }
}
