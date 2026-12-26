//! Dictation in a composer (`useDictation.ts`; ADR-017), the first time and every time after. Pressing the microphone
//! with no speech model on this computer opens the composer's tray, which offers it; nothing comes down until the person
//! says Download. The microphone is asked for first, so a no costs nothing. Once the model is here, and if the tray is
//! still open, it listens. What is said shows faint at the caret as it is said ([`super::live`]), and is written there
//! once it stops, with the project's own names spelt as its code spells them ([`super::vocabulary`]); never sent. Escape
//! while listening throws it away.
//!
//! ⌘⇧D (Ctrl+Shift+D elsewhere) starts and stops it from anywhere in the window; held down, letting go stops it. With
//! the caret in a composer's field it dictates there; with it anywhere else, composer on screen or not, the window's own
//! loose dictation has it, written down unplaced for the person to place.
//!
//! Asking where things stand happens on the first press, not as the composer shows, so a window that never dictates
//! never starts the speech process.
//!
//! What is said belongs to the thread, not the composer ([`super::sessions`]). One thread listens at a time: starting in
//! another writes down what the first heard.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use althar_client::Workspace;
use althar_client::dictation::{
    Dictates, Going, Microphone, Permission, Refused, SettingsPane, Standing, Stopped,
};
use althar_contract::{GetVocabularyPayload, calls};
use althar_kit::foundations::vocabulary::DictationSetup;
use althar_kit_composer::composer::ComposerField;
use althar_kit_composer::dictation_tray::DictationState;

use super::live::{Live, LiveReport, Transcribe, joined};
use super::microphones;
use super::sessions::{Destination, Dictations, Hears, Phase};
use super::text::{bytes, length_of, time_left};
use super::vocabulary::{Vocabulary, respell, vocabulary_of};
use crate::model::{Scope, Task};

/// Held this long, in ms, the shortcut is held to talk: letting go stops.
const HELD: u64 = 500;
/// How often the microphones there are are read again while one the person chose is heard, in ms.
const LOOKS: u64 = 3000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Problem {
    Denied,
    NoMicrophone,
    Stopped { got: u64, size: u64 },
    NoRoom { need: u64, free: u64 },
}

impl Problem {
    /// The download's own, which stay when the tray is put away.
    fn of_download(self) -> bool {
        matches!(self, Problem::Stopped { .. } | Problem::NoRoom { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Download {
    got: u64,
    size: u64,
    /// Bytes a second, smoothed; 0 until it is known.
    rate: f64,
    at: u64,
}

#[derive(Default)]
struct State {
    known: Option<Standing>,
    download: Option<Download>,
    open: bool,
    /// The system is asked for the microphone.
    asking: bool,
    /// The microphone is opening.
    opening: bool,
    problem: Option<Problem>,
    prepared: bool,
    /// Download was pressed: once the model is here, it listens, if the tray is still open.
    listen_when_here: bool,
    microphones: Vec<Microphone>,
    /// The list of microphones is open: Escape closes it, not what is being said.
    inputs_open: bool,
    /// When the shortcut was pressed to start it.
    pressed_at: Option<u64>,
    /// Whose names it spells: the workspace, and the project.
    about: Option<(Rc<Workspace>, String)>,
}

pub(super) struct Inner {
    dictations: Dictations,
    host: Rc<dyn Dictates>,
    pub key: String,
    /// Dictation with no composer to say it to: always carried with the person, its words kept in the draft until they
    /// place them, and the shortcut its where the caret is in no composer.
    loose: bool,
    scope: Scope,
    state: RefCell<State>,
    field: ComposerField,
    shown: Cell<bool>,
    _hears: Hears,
    going: RefCell<Option<Task>>,
    looking: RefCell<Option<Task>>,
}

/// The composers that dictate, the one shown last at the end, and the window's own.
#[derive(Default)]
pub(super) struct Claims {
    composers: RefCell<Vec<(u64, Weak<Inner>)>>,
    window: RefCell<Option<(u64, Weak<Inner>)>>,
}

/// A composer that shows, until it is dropped.
pub struct Showing {
    voice: Voice,
    claim: u64,
}

impl Drop for Showing {
    fn drop(&mut self) {
        let (inner, dictations) = (&self.voice.0, &self.voice.0.dictations);
        let claims = &dictations.0.claims;
        inner.shown.set(false);
        if inner.loose {
            let mut window = claims.window.borrow_mut();
            if window.as_ref().is_some_and(|(id, _)| *id == self.claim) {
                *window = None;
            }
            drop(window);
            let last = dictations.held(&inner.key, |held| {
                held.shown = held.shown.saturating_sub(1);
                held.shown == 0
            });
            if last && dictations.read(&inner.key, |session| session.phase == Phase::Listening) {
                dictations.cancel(&inner.key);
            }
            dictations.let_go_if_idle(&inner.key);
        } else {
            (claims.composers.borrow_mut()).retain(|(id, _)| *id != self.claim);
            dictations.composer_shown(&inner.key, false);
        }
    }
}

/// Dictation into the draft kept under a key, the thread's, which it outlives its composer for. Clones are the same.
#[derive(Clone)]
pub struct Voice(pub(super) Rc<Inner>);

impl Voice {
    /// The dictation of the composer of the draft at `key`, telling `scope` as what it shows changes.
    pub fn new(dictations: &Dictations, host: Rc<dyn Dictates>, key: &str, scope: &Scope) -> Voice {
        Voice::made(dictations, host, key, false, scope)
    }

    /// The window's own, with no composer to say it to.
    pub fn loose(
        dictations: &Dictations,
        host: Rc<dyn Dictates>,
        key: &str,
        scope: &Scope,
    ) -> Voice {
        Voice::made(dictations, host, key, true, scope)
    }

    fn made(
        dictations: &Dictations,
        host: Rc<dyn Dictates>,
        key: &str,
        loose: bool,
        scope: &Scope,
    ) -> Voice {
        let tells = scope.clone();
        let going = host.listen();
        let voice = Voice(Rc::new(Inner {
            // Any thread's: what another carries shows over this composer.
            _hears: dictations.listen(None, move || tells.changed()),
            dictations: dictations.clone(),
            host,
            key: key.to_owned(),
            loose,
            scope: scope.clone(),
            state: RefCell::default(),
            field: ComposerField::default(),
            shown: Cell::new(false),
            going: RefCell::default(),
            looking: RefCell::default(),
        }));
        let me = Rc::downgrade(&voice.0);
        *voice.0.going.borrow_mut() = Some(scope.spawn(async move {
            while let Ok(going) = going.recv().await {
                let Some(inner) = me.upgrade() else { return };
                Voice(inner).heard(going);
            }
        }));
        voice
    }

    pub fn dictations(&self) -> &Dictations {
        &self.0.dictations
    }

    pub fn key(&self) -> &str {
        &self.0.key
    }

    /// Whether the composer's field is dictation's: it listens, or writes down what it heard.
    pub fn writing(&self) -> bool {
        self.0.dictations.session(&self.0.key).phase != Phase::Idle
    }

    /// Where the composer says its caret is, for what is said to land there.
    pub fn field(&self) -> &ComposerField {
        &self.0.field
    }

    /// Whose it is, for the pill that carries it once the person leaves, and the project dictated about, whose names are
    /// spelt as its code spells them.
    pub fn about(&self, to: Option<Destination>, project: Option<(&Rc<Workspace>, &str)>) {
        (self.0.dictations).held(&self.0.key, |held| held.to = to);
        self.change(|state| {
            state.about = project.map(|(workspace, id)| (workspace.clone(), id.to_owned()))
        });
    }

    /// The composer shows, until what this gives is dropped: what is written down lands at its caret, and nothing is
    /// carried.
    pub fn show(&self) -> Showing {
        let dictations = &self.0.dictations;
        let claim = dictations.number();
        let me = (claim, Rc::downgrade(&self.0));
        self.0.shown.set(true);
        if self.0.loose {
            *dictations.0.claims.window.borrow_mut() = Some(me);
            dictations.held(&self.0.key, |held| held.shown += 1);
        } else {
            dictations.0.claims.composers.borrow_mut().push(me);
            dictations.composer_shown(&self.0.key, true);
        }
        Showing {
            voice: self.clone(),
            claim,
        }
    }

    fn change<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        change(&mut self.0.state.borrow_mut())
    }

    fn tell<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let out = self.change(change);
        self.0.scope.changed();
        out
    }

    fn phase(&self) -> Phase {
        (self.0.dictations).read(&self.0.key, |session| session.phase)
    }

    fn detach(&self, work: impl AsyncFnOnce(Voice) + 'static) {
        let me = self.clone();
        self.0.scope.detach(async move { work(me).await });
    }

    async fn refresh(&self) -> Standing {
        let standing = self.0.host.standing().await;
        let at = self.0.scope.now();
        self.tell(|state| {
            let model = standing.model;
            if standing.downloading {
                state.download.get_or_insert(Download {
                    got: model.got,
                    size: model.size,
                    rate: 0.,
                    at,
                });
            }
            state.known = Some(standing.clone());
        });
        standing
    }

    /// The microphone, asked for where the system asks; false, with the tray saying so, where it was refused.
    async fn microphone(&self, standing: &Standing) -> bool {
        match standing.microphone {
            Permission::Granted => return true,
            Permission::Denied => {}
            Permission::Ask => {
                self.tell(|state| (state.asking, state.open) = (true, true));
                let allowed = self.0.host.allow().await;
                self.tell(|state| {
                    state.asking = false;
                    if let (true, Some(known)) = (allowed, &mut state.known) {
                        known.microphone = Permission::Granted;
                    }
                });
                if allowed {
                    return true;
                }
            }
        }
        self.tell(|state| (state.problem, state.open) = (Some(Problem::Denied), true));
        false
    }

    /// What writes down what was said, with the project's names spelt as its code spells them, read once a window as
    /// someone first dictates in it; dictation goes on without them meanwhile.
    fn transcribe(&self) -> Transcribe {
        let vocabularies = self.0.dictations.clone();
        let about = self.change(|state| state.about.clone());
        let of =
            (about.as_ref()).map(|(workspace, project)| (workspace.id.clone(), project.clone()));
        if let (Some(of), Some((workspace, project_id))) = (of.clone(), about)
            && !vocabularies.0.vocabularies.borrow().contains_key(&of)
        {
            let keeps = vocabularies.clone();
            self.0.scope.detach(async move {
                let read = workspace
                    .calls()
                    .call::<calls::GetVocabulary>(GetVocabularyPayload {
                        project_id,
                        extra: Default::default(),
                    });
                if let Ok(words) = read.await {
                    let words = Rc::new(vocabulary_of(&words));
                    keeps.0.vocabularies.borrow_mut().insert(of, words);
                }
            });
        }
        let host = self.0.host.clone();
        Rc::new(move |samples| {
            let written = host.transcribe(samples);
            let (vocabularies, of) = (vocabularies.clone(), of.clone());
            Box::pin(async move {
                let text = written.await?;
                let known: Option<Rc<Vocabulary>> =
                    of.and_then(|of| vocabularies.0.vocabularies.borrow().get(&of).cloned());
                Ok(match known {
                    Some(known) => respell(&text, &known),
                    None => text,
                })
            })
        })
    }

    async fn listen(&self, standing: Standing) {
        if !self.microphone(&standing).await {
            return;
        }
        // The person left while the system asked: nothing to listen for.
        if !self.0.shown.get() || self.change(|state| std::mem::replace(&mut state.opening, true)) {
            return;
        }
        let (dictations, key) = (&self.0.dictations, &self.0.key);
        // One thread listens at a time: one carried from elsewhere is written down first.
        for other in dictations.listening_in() {
            if other != *key {
                dictations.stop(&other);
            }
        }
        let transcribe = self.transcribe();
        dictations.held(key, |held| held.transcribe = Some(transcribe.clone()));
        // The model loads while the person talks, so its first words don't wait for it; writing down waits if it must.
        if !self.change(|state| std::mem::replace(&mut state.prepared, true)) {
            let preparing = self.0.host.prepare();
            self.detach(async move |me| {
                if preparing.await.is_err() {
                    me.change(|state| state.prepared = false);
                }
            });
        }
        let writer = {
            let (shows, of) = (dictations.clone(), key.clone());
            Live::new(
                transcribe,
                move |text| {
                    let interim = joined(&text.settled, &text.unsettled);
                    shows.change(&of, |session| session.interim = interim);
                },
                // A pass as they stopped that wrote fewer words than showed goes in the log, as counts only, so a loss
                // can be traced.
                |ended: LiveReport| {
                    if ended.whole.is_none_or(|whole| whole < ended.shown) {
                        eprintln!("[dictation] the last pass wrote less than showed: {ended:?}");
                    }
                },
                &dictations.0.scope,
            )
        };
        let input = self.input();
        let (frames, moments) = async_channel::unbounded();
        let recording = self.0.host.record(input.clone(), frames).await;
        self.change(|state| state.opening = false);
        let recording = match recording {
            Ok(recording) => recording,
            Err(why) => {
                let problem = match why {
                    Refused::Denied => Problem::Denied,
                    Refused::Missing | Refused::Broken(_) => Problem::NoMicrophone,
                };
                self.tell(|state| (state.problem, state.open) = (Some(problem), true));
                return;
            }
        };
        // The person left while the microphone opened: it closes, having heard nothing yet, so nothing listens where
        // nobody sees.
        if !self.0.shown.get() {
            return;
        }
        let words = dictations.drafts().text(key).len();
        let at = self.0.field.caret().unwrap_or(words);
        // With no composer of its own, it is carried from the first word.
        let away = self.0.loose.then(|| dictations.number());
        dictations.held(key, |held| held.hearing = input);
        self.tell(|state| (state.problem, state.open) = (None, false));
        dictations.begin(key, recording, moments, writer, at, away);
        // The system names its microphones once one may be used.
        self.look();
    }

    /// The microphone to hear: the one chosen, where it is there.
    fn input(&self) -> Option<String> {
        let chosen = microphones::chosen(&self.0.dictations.0.saved);
        self.change(|state| microphones::to_use(chosen.as_ref(), &state.microphones))
    }

    /// Reads which microphones there are, and hears from now on the one to hear; again and again while it listens and
    /// the person chose one, which may go and come back.
    fn look(&self) {
        let me = Rc::downgrade(&self.0);
        let host = self.0.host.clone();
        let scope = self.0.scope.clone();
        *self.0.looking.borrow_mut() = Some(self.0.scope.spawn(async move {
            loop {
                let there = host.microphones().await;
                let Some(me) = me.upgrade().map(Voice) else {
                    return;
                };
                if me.change(|state| state.microphones != there) {
                    me.tell(|state| state.microphones = there);
                }
                let dictations = &me.0.dictations;
                dictations.hear(&me.0.key, me.input());
                if me.phase() != Phase::Listening
                    || microphones::chosen(&dictations.0.saved).is_none()
                {
                    return;
                }
                drop(me);
                scope.sleep(LOOKS).await;
            }
        }));
    }

    /// The menu beside the microphone opened, or closed.
    pub fn inputs_open(&self, open: bool) {
        self.change(|state| state.inputs_open = open);
        if open {
            self.look();
        }
    }

    /// Chooses a microphone, none for the system's default: kept for next time, and heard from now on where it is
    /// listening.
    pub fn choose_input(&self, id: Option<&str>) {
        let dictations = &self.0.dictations;
        let one = self.change(|state| {
            let there = state.microphones.iter();
            id.and_then(|id| there.clone().find(|one| one.id == id).cloned())
        });
        microphones::choose(&dictations.0.saved, one.as_ref());
        dictations.hear(&self.0.key, self.input());
        self.0.scope.changed();
    }

    async fn start_download(&self, standing: Standing) {
        let (got, size) = (standing.model.got, standing.model.size);
        let at = self.0.scope.now();
        self.tell(|state| {
            state.problem = None;
            state.download.get_or_insert(Download {
                got,
                size,
                rate: 0.,
                at,
            });
        });
        if self.0.host.download().await.is_err() {
            self.tell(|state| {
                state.download = None;
                state.problem = Some(Problem::Stopped { got, size });
            });
        }
    }

    /// The tray's Download: the microphone first, then the model, then listening once it is here.
    pub fn accept(&self) {
        self.detach(async |me| {
            let standing = me.refresh().await;
            if me.microphone(&standing).await {
                me.change(|state| state.listen_when_here = true);
                me.start_download(standing).await;
            }
        });
    }

    /// The composer's microphone.
    pub fn press(&self) {
        if self.phase() != Phase::Idle || self.change(|state| state.asking || state.opening) {
            return;
        }
        self.detach(async |me| {
            let standing = me.refresh().await;
            if standing.model.ready {
                return me.listen(standing).await;
            }
            me.tell(|state| {
                state.open = !state.open;
                if !state.open {
                    state.problem = state.problem.filter(|problem| problem.of_download());
                }
            });
        });
    }

    pub fn stop(&self) {
        self.0.dictations.stop(&self.0.key);
    }

    fn heard(&self, going: Going) {
        let at = self.0.scope.now();
        match going {
            Going::Progress { got, size } => self.tell(|state| {
                let rate = match state.download {
                    Some(was) if at > was.at => {
                        let now = (got as f64 - was.got as f64) * 1000. / (at - was.at) as f64;
                        if was.rate == 0. {
                            now
                        } else {
                            was.rate * 0.85 + now * 0.15
                        }
                    }
                    was => was.map_or(0., |was| was.rate),
                };
                state.download = Some(Download {
                    got,
                    size,
                    rate,
                    at,
                });
            }),
            Going::Downloaded => {
                let listens = self.tell(|state| {
                    state.download = None;
                    if let Some(known) = &mut state.known {
                        known.model.ready = true;
                        known.model.got = known.model.size;
                        known.downloading = false;
                        known.microphone = Permission::Granted;
                    }
                    let listens = std::mem::take(&mut state.listen_when_here) && state.open;
                    state.known.clone().filter(|_| listens)
                });
                if let Some(standing) = listens {
                    self.detach(async move |me| me.listen(standing).await);
                }
            }
            Going::Stopped { why, got, size } => self.tell(|state| {
                state.download = None;
                state.problem = Some(match why {
                    Stopped::Space { need, free } => Problem::NoRoom { need, free },
                    Stopped::Network | Stopped::Damaged => Problem::Stopped { got, size },
                });
                state.open = true;
            }),
            Going::Cancelled | Going::Removed => self.tell(|state| {
                state.download = None;
                state.problem = None;
                state.listen_when_here = false;
                if let Some(known) = &mut state.known {
                    known.model.ready = false;
                    known.model.got = 0;
                    known.downloading = false;
                }
            }),
        }
    }

    /// The tray on the composer's top, when it shows.
    pub fn tray(&self) -> Option<DictationState> {
        let failed = (self.0.dictations).read(&self.0.key, |session| {
            session.failed.as_ref().map(|said| said.seconds)
        });
        let state = self.0.state.borrow();
        if !state.open && state.problem.is_none() && failed.is_none() {
            return None;
        }
        if let Some(problem) = state.problem {
            return Some(match problem {
                Problem::Denied => DictationState::Denied,
                Problem::NoMicrophone => DictationState::NoMicrophone,
                Problem::Stopped { got, size } => DictationState::Stopped {
                    got: bytes(got),
                    size: bytes(size),
                    progress: got as f64 / size as f64,
                },
                Problem::NoRoom { need, free } => DictationState::NoRoom {
                    need: bytes(need),
                    free: bytes(free),
                },
            });
        }
        // What couldn't be written down waits here, the person back or not, until they try again or throw it away.
        if let Some(seconds) = failed {
            return Some(DictationState::Failed {
                said: Some(length_of(seconds)),
            });
        }
        if state.asking {
            return Some(DictationState::Asking);
        }
        if let Some(Download {
            got, size, rate, ..
        }) = state.download
        {
            return Some(DictationState::Downloading {
                got: bytes(got),
                size: bytes(size),
                left: time_left(size.saturating_sub(got) as f64, rate),
                progress: got as f64 / size as f64,
            });
        }
        (state.known.as_ref())
            .filter(|known| !known.model.ready)
            .map(|known| DictationState::Offer {
                size: bytes(known.model.size),
            })
    }

    /// How much of a download is done, where the tray doesn't say it.
    pub fn progress(&self) -> Option<f32> {
        let progress = (self.0.state.borrow().download).map(|now| now.got as f32 / now.size as f32);
        progress.filter(|_| self.tray().is_none())
    }

    /// The microphones to choose from, and the one heard, none for the default.
    pub fn inputs(&self) -> (Vec<Microphone>, Option<String>) {
        let there = self.0.state.borrow().microphones.clone();
        let input = (self.input()).filter(|input| there.iter().any(|one| one.id == *input));
        (there, input)
    }

    /// The tray's Cancel: stops the download and keeps nothing of it.
    pub fn cancel_download(&self) {
        self.tell(|state| {
            state.listen_when_here = false;
            state.open = false;
            state.problem = None;
            state.download = None;
        });
        let cancelling = self.0.host.cancel();
        self.0.scope.detach(async move {
            let _ = cancelling.await;
        });
    }

    /// The tray's Try again: carries on a stopped download, or writes down what couldn't be.
    pub fn retry(&self) {
        let (problem, known) = self.change(|state| (state.problem, state.known.clone()));
        if problem.is_none() && matches!(self.tray(), Some(DictationState::Failed { .. })) {
            let (dictations, key) = (&self.0.dictations, &self.0.key);
            let transcribe = self.transcribe();
            dictations.held(key, |held| held.transcribe = Some(transcribe));
            dictations.retry(key);
        } else if let Some(standing) = known {
            self.detach(async move |me| me.start_download(standing).await);
        }
    }

    /// The system's settings the tray can open now: its microphone's privacy, or its sound input.
    pub fn settings(&self) -> Option<SettingsPane> {
        let state = self.0.state.borrow();
        let pane = match state.problem? {
            Problem::Denied => SettingsPane::Privacy,
            Problem::NoMicrophone => SettingsPane::Sound,
            _ => return None,
        };
        (state.known.as_ref())
            .is_some_and(|known| known.settings)
            .then_some(pane)
    }

    pub fn open_settings(&self) {
        if let Some(pane) = self.settings() {
            let opening = self.0.host.open_settings(pane);
            self.0.scope.detach(async move {
                opening.await;
            });
        }
    }

    /// The tray's Throw it away.
    pub fn discard(&self) {
        self.tell(|state| state.open = false);
        self.0.dictations.discard(&self.0.key);
    }

    /// Whether the tray can be put away: what was said and couldn't be written down goes only by Throw it away.
    pub fn dismissable(&self) -> bool {
        !matches!(self.tray(), Some(tray) if tray.kind() == DictationSetup::Failed)
    }

    pub fn dismiss(&self) {
        self.tell(|state| {
            state.open = false;
            state.problem = state.problem.filter(|problem| problem.of_download());
        });
    }

    fn shortcut_down(&self) {
        if self.phase() == Phase::Listening {
            self.change(|state| state.pressed_at = None);
            return self.stop();
        }
        let at = self.0.scope.now();
        self.change(|state| state.pressed_at = Some(at));
        self.press();
    }

    fn shortcut_up(&self) {
        let now = self.0.scope.now();
        let pressed = self.change(|state| state.pressed_at.take());
        let held = pressed.is_some_and(|at| now >= at + HELD);
        if held && self.phase() == Phase::Listening {
            self.stop();
        }
    }
}

impl Dictations {
    /// Who hears the shortcut: the composer that has the caret, or that listens; and anywhere else, the window's own,
    /// which writes it down unplaced, to be placed where the person chooses. A window without its own leaves it to the
    /// composer shown last.
    fn heard_by(&self) -> Option<Voice> {
        let composers: Vec<Voice> = (self.0.claims.composers.borrow().iter())
            .filter_map(|(_, one)| one.upgrade().map(Voice))
            .collect();
        let takes = |one: &&Voice| one.phase() == Phase::Listening || one.0.field.focused();
        let window = self.0.claims.window.borrow();
        let window = window.as_ref().and_then(|(_, one)| one.upgrade());
        (composers.iter().rev().find(takes).cloned())
            .or(window.map(Voice))
            .or_else(|| composers.last().cloned())
    }

    /// The shortcut, pressed: it starts or stops. What listens carried, away from its composer, is stopped by it before
    /// the composer on screen would start its own.
    pub fn shortcut_down(&self) {
        let carried = (self.carrying().key)
            .filter(|key| self.read(key, |session| session.phase == Phase::Listening));
        match carried {
            Some(key) => self.stop(&key),
            None => {
                if let Some(voice) = self.heard_by() {
                    voice.shortcut_down();
                }
            }
        }
    }

    /// The shortcut let go: held down to talk, it stops.
    pub fn shortcut_up(&self) {
        if let Some(voice) = self.heard_by() {
            voice.shortcut_up();
        }
    }

    /// Escape while a composer on screen listens throws it away, before anything else hears it; whether it did. What a
    /// pill carries is never lost by a key.
    pub fn escape(&self) -> bool {
        let listening = (self.0.claims.composers.borrow().iter())
            .filter_map(|(_, one)| one.upgrade().map(Voice))
            .find(|one| one.phase() == Phase::Listening && !one.change(|state| state.inputs_open));
        if let Some(voice) = &listening {
            self.cancel(&voice.0.key);
        }
        listening.is_some()
    }
}
