//! Dictation in each thread, kept by the thread rather than by its composer (`sessions.ts`), so leaving doesn't lose
//! what was said. What is being written down goes on once the person leaves, and lands in that thread's draft; come back
//! while it is still being written, and the composer shows it is; come back after, and the words are there, with a quiet
//! note that they came while the person was away. What couldn't be written down is kept here, to try again from the
//! composer's tray.
//!
//! Listening goes on as the person leaves: they often go to look at what they are talking about. What they say is then
//! carried with them, in a pill over the composer on screen, or at the window's foot where there is none
//! (`carried_view`), always saying whose it is, until it is sent, kept for later, thrown away, or they are back at its
//! composer.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::{Rc, Weak};

use althar_client::Workspace;
use althar_client::dictation::{Frame, RATE, Records};
use althar_client::press::command_id;
use althar_contract::{Disposition, SendPayload, calls};
use futures_lite::future::BoxedLocal;

use super::live::{Live, Transcribe};
use super::vocabulary::Vocabulary;
use super::voice::Claims;
use crate::model::{Scope, Task};
use crate::navigation::Place;
use crate::shared::composer::drafts::Drafts;
use crate::state::Saved;

/// The longest anyone dictates in one go, in seconds; it stops and writes it down there.
pub const LONGEST: u32 = 5 * 60;
/// Shorter than this (0.3 s) is a tap on the button, not something said.
const SHORTEST: usize = RATE as usize * 3 / 10;
/// Retry a failed pass after stopping, while the recording is still being written down, in ms.
const RETRY_DELAYS: [u64; 2] = [100, 250];
/// How many bars the composer draws.
pub const BARS: usize = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Listening,
    Writing,
}

/// What was heard, and how long the clock said it was.
#[derive(Debug, Default, PartialEq)]
pub struct Said {
    pub samples: Vec<f32>,
    pub seconds: u32,
}

/// What a thread's composer shows of its dictation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub phase: Phase,
    /// How long it has listened.
    pub seconds: u32,
    /// How loud, latest last, while it listens.
    pub levels: [f32; BARS],
    /// What is heard and not yet written.
    pub interim: String,
    /// Where in the draft what is said lands: the field's caret as it started listening.
    pub at: usize,
    /// What was said and couldn't be written down, kept to try again.
    pub failed: Option<Rc<Said>>,
    /// Which failure that is, so one is told from the next.
    pub failure: u64,
    /// The draft as it stood once what was said was written into it while the person was away; none where it was written
    /// with them there.
    pub arrived: Option<String>,
    /// When the person left its composer while it listened or was written down, in the order they left them: it is
    /// carried with them since. None while its composer shows, or once dealt with.
    pub away: Option<u64>,
    /// What is being sent from the pill that carries it, wherever the person goes meanwhile. Out of the draft while it
    /// goes, so its composer can't send it again, and back in front of what is there if it didn't go.
    pub sending: Option<String>,
}

impl Session {
    /// Whether it is as it was before any: nothing said, kept, carried or on its way.
    fn settled(&self) -> bool {
        self.phase == Phase::Idle
            && self.interim.is_empty()
            && self.failed.is_none()
            && self.arrived.is_none()
            && self.away.is_none()
            && self.sending.is_none()
    }
}

/// Whose a thread's dictation is, and how to get it there from elsewhere.
#[derive(Clone)]
pub struct Destination {
    /// Whose it is: "To the coordinator · althar".
    pub to: String,
    /// Its composer, to go back to; none for what was said from anywhere, with no composer to say it to (`loose`).
    pub back: Option<Place>,
    /// The thread it is sent to, on its workspace; none where it can't be sent from elsewhere, and only its own composer
    /// may send it (a task with no lead on it).
    pub thread: Option<(Rc<Workspace>, String)>,
    /// Sending it there: "Send to the coordinator".
    pub send: String,
    /// Putting another thread's dictation in this one's composer instead: "Move it to this task".
    pub take: String,
}

/// What a thread's dictation holds that nothing draws.
#[derive(Default)]
pub(super) struct Handles {
    /// Which it is: a thread's dictation forgotten and begun again is another.
    id: u64,
    pub recording: Option<Box<dyn Records>>,
    pub writer: Option<Live>,
    /// The microphone the recording was last told to hear.
    pub hearing: Option<String>,
    /// How many of the thread's composers show.
    pub shown: usize,
    /// Whose it is, as its composer last said.
    pub to: Option<Destination>,
    /// Writes down what was said, as the composer that listened writes it.
    pub transcribe: Option<Transcribe>,
    /// The clock while it listens, which goes on away from its composer.
    clock: Option<Task>,
    /// What hears its moments.
    hears: Option<Task>,
}

impl Handles {
    /// Whether nothing of it is under way, nor its composer shown.
    fn unheld(&self) -> bool {
        self.shown == 0 && self.recording.is_none() && self.writer.is_none() && self.clock.is_none()
    }
}

/// What is carried, and where: the thread last left (if any is), and the thread whose composer is on screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carrying {
    pub key: Option<String>,
    pub here: Option<String>,
}

type Listener = Rc<dyn Fn()>;

pub(super) struct Inner {
    pub scope: Scope,
    pub drafts: Drafts,
    pub saved: Saved,
    sessions: RefCell<BTreeMap<String, Session>>,
    handles: RefCell<BTreeMap<String, Handles>>,
    /// The threads whose composer shows, the one shown last at the end.
    showing: RefCell<Vec<String>>,
    /// Each who hears, of one thread's change or, with none, of any's and of composers coming and going.
    listeners: RefCell<Vec<(u64, Option<String>, Listener)>>,
    next: Cell<u64>,
    /// Each project's names, by its workspace and id, read once a window.
    pub vocabularies: RefCell<HashMap<(String, String), Rc<Vocabulary>>>,
    pub claims: Claims,
}

/// Every thread's dictation the window holds. Clones are the same.
#[derive(Clone)]
pub struct Dictations(pub(super) Rc<Inner>);

/// A listener, until it is dropped.
pub struct Hears {
    inner: Weak<Inner>,
    id: u64,
}

impl Drop for Hears {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.upgrade() {
            let mut listeners = inner.listeners.borrow_mut();
            listeners.retain(|(id, ..)| *id != self.id);
        }
    }
}

/// `words` put in `now` at `at`, with a space either side where it needs one, and where the caret goes after them.
fn inserted(now: &str, at: usize, words: &str) -> (String, usize) {
    let mut at = at.min(now.len());
    while !now.is_char_boundary(at) {
        at -= 1;
    }
    let (before, after) = now.split_at(at);
    let parts = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
    let lead = if parts(before.chars().next_back()) {
        " "
    } else {
        ""
    };
    let trail = if parts(after.chars().next()) { " " } else { "" };
    let caret = before.len() + lead.len() + words.len();
    (format!("{before}{lead}{words}{trail}{after}"), caret)
}

/// Two recordings that couldn't be written down, as one, to try again together.
fn together(kept: Option<&Said>, said: Rc<Said>) -> Rc<Said> {
    let Some(kept) = kept else { return said };
    Rc::new(Said {
        samples: [&kept.samples[..], &said.samples].concat(),
        seconds: kept.seconds + said.seconds,
    })
}

impl Dictations {
    /// The window's, over what it keeps: one for every screen.
    pub fn of(saved: &Saved, scope: &Scope) -> Dictations {
        let scope = Scope::new(scope.runtime().clone(), || {});
        let drafts = Drafts::of(saved, &scope);
        saved.once(|| {
            Dictations(Rc::new(Inner {
                scope,
                drafts,
                saved: saved.clone(),
                sessions: RefCell::default(),
                handles: RefCell::default(),
                showing: RefCell::default(),
                listeners: RefCell::default(),
                next: Cell::new(0),
                vocabularies: RefCell::default(),
                claims: Claims::default(),
            }))
        })
    }

    pub(super) fn number(&self) -> u64 {
        let next = self.0.next.get() + 1;
        self.0.next.set(next);
        next
    }

    pub fn drafts(&self) -> &Drafts {
        &self.0.drafts
    }

    pub fn session(&self, key: &str) -> Session {
        self.read(key, Session::clone)
    }

    pub(super) fn read<R>(&self, key: &str, read: impl FnOnce(&Session) -> R) -> R {
        match self.0.sessions.borrow().get(key) {
            Some(session) => read(session),
            None => read(&Session::default()),
        }
    }

    /// What a thread's dictation holds, made where it holds nothing yet. `change` calls nothing that reads it again.
    pub(super) fn held<R>(&self, key: &str, change: impl FnOnce(&mut Handles) -> R) -> R {
        let mut handles = self.0.handles.borrow_mut();
        let held = handles.entry(key.to_owned()).or_insert_with(|| Handles {
            id: self.number(),
            ..Handles::default()
        });
        change(held)
    }

    pub fn destination(&self, key: &str) -> Option<Destination> {
        self.0.handles.borrow().get(key)?.to.clone()
    }

    /// Changes a thread's dictation, its composer on screen or not. Back to nothing with no composer of its own showing,
    /// it is forgotten rather than kept: there would be one for every thread ever dictated in.
    pub fn change(&self, key: &str, change: impl FnOnce(&mut Session)) {
        let was = self.session(key);
        let mut next = was.clone();
        change(&mut next);
        if next == was {
            return;
        }
        let forgotten =
            next.settled() && (self.0.handles.borrow().get(key)).is_none_or(Handles::unheld);
        if forgotten {
            self.forget(key);
        } else {
            self.0.sessions.borrow_mut().insert(key.to_owned(), next);
        }
        self.told(Some(key));
    }

    fn forget(&self, key: &str) {
        self.0.sessions.borrow_mut().remove(key);
        // Dropped once nothing borrows it: a recording let go may take a moment.
        let held = self.0.handles.borrow_mut().remove(key);
        drop(held);
    }

    /// Forgets a thread's dictation once it holds nothing and no composer of the thread shows.
    pub(super) fn let_go_if_idle(&self, key: &str) {
        let unheld = (self.0.handles.borrow().get(key)).is_none_or(Handles::unheld);
        if unheld && self.read(key, Session::settled) {
            self.forget(key);
        }
    }

    /// Tells who hears `key`'s changes, or, with none, only those who hear every thread's.
    fn told(&self, key: Option<&str>) {
        let listeners: Vec<Listener> = (self.0.listeners.borrow().iter())
            .filter(|(_, of, _)| of.is_none() || of.as_deref() == key)
            .map(|(.., listener)| listener.clone())
            .collect();
        for listener in listeners {
            listener();
        }
    }

    /// Hears `key`'s dictation change, or, with none, any's, and composers coming and going under what is carried.
    pub fn listen(&self, key: Option<&str>, listener: impl Fn() + 'static) -> Hears {
        let id = self.number();
        let mut listeners = self.0.listeners.borrow_mut();
        listeners.push((id, key.map(str::to_owned), Rc::new(listener)));
        Hears {
            inner: Rc::downgrade(&self.0),
            id,
        }
    }

    /// The threads that listen now, wherever their composer is.
    pub fn listening_in(&self) -> Vec<String> {
        (self.0.sessions.borrow().iter())
            .filter(|(_, session)| session.phase == Phase::Listening)
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// A thread's composer shows, or stops showing. Leaving it goes on listening, or writing down, carried with the
    /// person.
    pub(super) fn composer_shown(&self, key: &str, shown: bool) {
        let was = self.carried();
        {
            let mut showing = self.0.showing.borrow_mut();
            if let Some(at) = showing.iter().rposition(|one| one == key) {
                showing.remove(at);
            }
            if shown {
                showing.push(key.to_owned());
            }
        }
        let left = self.held(key, |held| {
            held.shown = if shown {
                held.shown + 1
            } else {
                held.shown.saturating_sub(1)
            };
            held.shown == 0
        });
        if shown {
            self.change(key, |session| session.away = None);
        } else {
            if left && self.read(key, |session| session.phase != Phase::Idle) {
                let away = self.number();
                self.change(key, |session| session.away = Some(away));
            }
            self.let_go_if_idle(key);
        }
        // Which composers show is seen only by what one left carries: with nothing carried, a composer that comes or goes, as
        // with each task opened, has no view drawn again.
        if self.carried() != was {
            self.told(None);
        }
    }

    /// What is carried and over which composer, where anything is.
    fn carried(&self) -> Option<Carrying> {
        Some(self.carrying()).filter(|carrying| carrying.key.is_some())
    }

    /// The dictation carried away from its composer, and the composer on screen.
    pub fn carrying(&self) -> Carrying {
        let sessions = self.0.sessions.borrow();
        let last = sessions
            .iter()
            .filter(|(_, session)| session.away.is_some())
            .max_by_key(|(_, session)| session.away);
        Carrying {
            key: last.map(|(key, _)| key.clone()),
            here: self.0.showing.borrow().last().cloned(),
        }
    }

    /// Whether what a thread with no composer of its own hears is still there to place: kept carried when what it heard
    /// next came to nothing.
    pub fn kept_away(&self, key: &str) -> Option<u64> {
        let nowhere = self.destination(key).is_some_and(|to| to.back.is_none());
        (nowhere && !self.0.drafts.text(key).trim().is_empty())
            .then(|| self.read(key, |session| session.away))
            .flatten()
    }

    /// How many threads' dictation is kept, for tests.
    pub fn kept(&self) -> usize {
        let handles = self.0.handles.borrow();
        let sessions = self.0.sessions.borrow();
        handles.len()
            + (sessions.keys())
                .filter(|key| !handles.contains_key(*key))
                .count()
    }

    /// It listens now, from `recording`, whose moments come on `frames`: its clock starts, wherever the person goes, and
    /// ends at the longest anyone dictates.
    pub(super) fn begin(
        &self,
        key: &str,
        recording: Box<dyn Records>,
        frames: async_channel::Receiver<Frame>,
        writer: Live,
        at: usize,
        away: Option<u64>,
    ) {
        let hears = {
            let (this, key) = (self.clone(), key.to_owned());
            self.0.scope.spawn(async move {
                while let Ok(frame) = frames.recv().await {
                    this.moment(&key, &frame);
                }
            })
        };
        let clock = {
            let (this, key) = (self.clone(), key.to_owned());
            self.0.scope.spawn(async move {
                loop {
                    this.0.scope.sleep(1000).await;
                    this.change(&key, |session| session.seconds += 1);
                    if this.read(&key, |session| session.seconds) >= LONGEST {
                        return this.stop(&key);
                    }
                }
            })
        };
        self.held(key, |held| {
            held.recording = Some(recording);
            held.writer = Some(writer);
            held.hears = Some(hears);
            held.clock = Some(clock);
        });
        self.change(key, |session| {
            *session = Session {
                phase: Phase::Listening,
                at,
                away,
                failed: session.failed.take(),
                failure: session.failure,
                sending: session.sending.take(),
                ..Session::default()
            };
        });
    }

    fn moment(&self, key: &str, frame: &Frame) {
        self.change(key, |session| {
            session.levels.rotate_left(1);
            session.levels[BARS - 1] = frame.level;
        });
        let Some(writer) = self.held(key, |held| held.writer.clone()) else {
            return;
        };
        writer.frame(frame, |from| {
            self.held(key, |held| {
                held.recording
                    .as_ref()
                    .map(|recording| recording.peek(from))
                    .unwrap_or_default()
            })
        });
    }

    /// Goes on from another microphone, where it listens and doesn't hear that one already.
    pub(super) fn hear(&self, key: &str, input: Option<String>) {
        self.held(key, |held| {
            if let Some(recording) = &held.recording
                && held.hearing != input
            {
                held.hearing = input.clone();
                recording.use_microphone(input);
            }
        });
    }

    /// Lets go of the clock and what hears it.
    fn quiet(&self, key: &str) -> (Option<Box<dyn Records>>, [Option<Task>; 2]) {
        self.held(key, |held| {
            let tasks = [held.clock.take(), held.hears.take()];
            (held.recording.take(), tasks)
        })
    }

    /// Stops listening in `key`, its composer on screen or not, and writes down what was said.
    pub fn stop(&self, key: &str) {
        let (Some(recording), _tasks) = self.quiet(key) else {
            return;
        };
        let samples = recording.stop();
        self.change(key, |session| session.levels = [0.; BARS]);
        if samples.len() < SHORTEST {
            return self.came_to_nothing(key);
        }
        let seconds = self.read(key, |session| session.seconds);
        let writer = self.held(key, |held| held.writer.take());
        self.write(key, Rc::new(Said { samples, seconds }), writer);
    }

    /// Throws away what `key` is hearing, its composer on screen or not.
    pub fn cancel(&self, key: &str) {
        let _gone = self.quiet(key);
        self.came_to_nothing(key);
    }

    fn came_to_nothing(&self, key: &str) {
        if let Some(writer) = self.held(key, |held| held.writer.take()) {
            writer.close();
        }
        let away = self.kept_away(key);
        self.change(key, |session| {
            session.phase = Phase::Idle;
            session.interim.clear();
            session.levels = [0.; BARS];
            session.away = away;
        });
    }

    /// Writes down all of what was said in `key`, at where it started: by the live writer as it stops, or again as it is
    /// retried. It lands in the thread's draft whether or not its composer still shows; written while none shows, the
    /// composer says so when the person is back. What can't be written down is kept, to try again.
    pub(super) fn write(&self, key: &str, said: Rc<Said>, writer: Option<Live>) {
        let (id, transcribe) = self.held(key, |held| (held.id, held.transcribe.clone()));
        self.change(key, |session| session.phase = Phase::Writing);
        let (this, key) = (self.clone(), key.to_owned());
        self.0.scope.detach(async move {
            let text = match transcribe {
                Some(transcribe) => {
                    let again = this.retrying(transcribe);
                    match writer {
                        Some(writer) => writer.finish(&said.samples, &again).await,
                        None => again(said.samples.clone()).await,
                    }
                }
                None => Err(String::new()),
            };
            // The window forgot the thread's dictation meanwhile: nothing to land in.
            if (this.0.handles.borrow().get(&key)).is_none_or(|held| held.id != id) {
                return;
            }
            this.wrote(&key, text, said);
        });
    }

    fn retrying(&self, transcribe: Transcribe) -> Transcribe {
        let scope = self.0.scope.clone();
        Rc::new(
            move |samples: Vec<f32>| -> BoxedLocal<Result<String, String>> {
                let (transcribe, scope) = (transcribe.clone(), scope.clone());
                Box::pin(async move {
                    for delay in RETRY_DELAYS {
                        if let Ok(text) = transcribe(samples.clone()).await {
                            return Ok(text);
                        }
                        scope.sleep(delay).await;
                    }
                    transcribe(samples).await
                })
            },
        )
    }

    fn wrote(&self, key: &str, text: Result<String, String>, said: Rc<Said>) {
        let Ok(text) = text else {
            let failure = self.number();
            return self.change(key, |session| {
                session.phase = Phase::Idle;
                session.interim.clear();
                session.failed = Some(together(session.failed.as_deref(), said));
                session.failure = failure;
            });
        };
        if text.is_empty() {
            // Nothing was heard: nothing to carry either.
            return self.came_to_nothing(key);
        }
        let drafts = &self.0.drafts;
        let away = self.held(key, |held| held.shown == 0);
        let (now, caret) = inserted(
            &drafts.text(key),
            self.read(key, |session| session.at),
            &text,
        );
        drafts.set_text(key, |_| now.clone());
        // Marked once, and kept through any edits: the agent that reads it is told it was dictated.
        drafts.set_dictated(key, true);
        if !away {
            drafts.focus_draft(key, Some(caret));
        }
        self.change(key, |session| {
            session.phase = Phase::Idle;
            session.interim.clear();
            session.arrived = away.then_some(now);
        });
    }

    /// Writes down again what couldn't be, once it isn't listening, so the two never write over each other.
    pub fn retry(&self, key: &str) {
        let (idle, failed) = self.read(key, |session| {
            (session.phase == Phase::Idle, session.failed.clone())
        });
        let Some(failed) = failed.filter(|_| idle) else {
            return;
        };
        self.change(key, |session| {
            session.failed = None;
            session.phase = Phase::Writing;
        });
        self.write(key, failed, None);
    }

    /// Throws away what couldn't be written down. Earlier words said from anywhere and not yet placed stay carried.
    pub fn discard(&self, key: &str) {
        let away = self.kept_away(key);
        self.change(key, |session| {
            session.failed = None;
            session.away = away;
        });
    }

    /// Dealt with: nothing carried, and no note in its composer that it came while the person was away.
    pub fn done(&self, key: &str) {
        self.change(key, |session| {
            session.away = None;
            session.arrived = None;
        });
    }

    /// Kept for later in its composer, which still says it came while the person was away.
    pub fn keep(&self, key: &str) {
        self.change(key, |session| session.away = None);
    }

    /// Carries what `key`'s draft holds from before the window was opened, written, to place; one of nothing goes.
    pub(super) fn carry_again(&self, key: &str) {
        if self.0.drafts.text(key).trim().is_empty() {
            return self.0.drafts.set_text(key, |_| String::new());
        }
        let away = self.number();
        self.change(key, |session| session.away = Some(away));
    }

    /// Sends what `key` carries to its thread, after what is under way: once, however often the pill is drawn again
    /// meanwhile. It leaves the draft as it goes, so its composer has nothing of it to send again, and what the person
    /// writes there meanwhile is theirs: untouched once it is there, after it if it didn't go, when `failed` is told.
    pub fn send(&self, key: &str, failed: impl FnOnce() + 'static) {
        let Some((workspace, thread_id)) = self.destination(key).and_then(|to| to.thread) else {
            return;
        };
        let drafts = &self.0.drafts;
        let draft = drafts.draft_of(key);
        let body = draft.text.trim().to_owned();
        let sent = self.session(key);
        if body.is_empty() || sent.sending.is_some() {
            return;
        }
        self.change(key, |session| session.sending = Some(body.clone()));
        drafts.sent(key);
        let sending = workspace.calls().call::<calls::Send>(SendPayload {
            body: body.clone(),
            command_id: command_id(),
            disposition: Disposition::AfterCurrent,
            thread_id,
            canvas_comments: None,
            comments: None,
            dictated: draft.dictated.then_some(true),
            files: None,
            images: None,
            extra: Default::default(),
        });
        let (this, key) = (self.clone(), key.to_owned());
        self.0.scope.detach(async move {
            let went = sending.await.is_ok();
            let drafts = &this.0.drafts;
            if went {
                this.change(&key, |session| session.sending = None);
                // Only what was carried as it went is dealt with: dictation started since, and carried in turn, goes on.
                let now = this.session(&key);
                if now.away == sent.away
                    && now.phase == sent.phase
                    && now.failed.is_none()
                    && drafts.text(&key).trim().is_empty()
                {
                    this.done(&key);
                }
                return;
            }
            drafts.set_text(&key, |now| match now.trim_start() {
                "" => body,
                now => format!("{body}\n\n{now}"),
            });
            if draft.dictated {
                drafts.set_dictated(&key, true);
            }
            failed();
            this.change(&key, |session| session.sending = None);
        });
    }

    /// Puts what `key` carries into the composer of `here` instead, after what is there, and its field takes the caret.
    pub fn move_to(&self, key: &str, here: &str) {
        let drafts = &self.0.drafts;
        self.place(key, here);
        drafts.focus_draft(here, None);
    }

    /// Puts what `key` carries into `to`'s draft, after what is there, and leaves nothing carried.
    fn place(&self, key: &str, to: &str) {
        let drafts = &self.0.drafts;
        let draft = drafts.draft_of(key);
        let text = draft.text.trim();
        if text.is_empty() {
            return;
        }
        drafts.add_to_draft(to, text);
        // The agent that reads it is told it was dictated.
        if draft.dictated {
            drafts.set_dictated(to, true);
        }
        drafts.set_text(key, |_| String::new());
        self.done(key);
    }

    /// Throws away what `key` holds written, where it has no composer to stay in.
    pub fn throw(&self, key: &str) {
        self.0.drafts.set_text(key, |_| String::new());
        self.done(key);
    }

    /// Puts what was said from anywhere (`draft_key::LOOSE`) into `to`'s draft.
    pub fn place_loose(&self, to: &str) {
        self.place(crate::shared::composer::drafts::draft_key::LOOSE, to);
        self.0.drafts.focus_draft(to, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_words_in_at_the_caret_with_the_spaces_they_need() {
        assert_eq!(inserted("", 0, "Said."), ("Said.".into(), 5));
        assert_eq!(inserted("One two", 3, "and"), ("One and two".into(), 7));
        assert_eq!(inserted("Onetwo", 3, "and"), ("One and two".into(), 7));
        // Past the end, or inside a letter: at the end, or before it.
        assert_eq!(inserted("One", 9, "two"), ("One two".into(), 7));
        assert_eq!(inserted("é", 1, "a"), ("a é".into(), 1));
    }
}
