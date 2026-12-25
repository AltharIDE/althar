//! Dictation in a composer and away from it, with a stand-in microphone and speech model (the renderer's
//! `carriedDictation.test.tsx`, `looseDictation.test.tsx` and `useDictation`'s own rules): what the first press offers,
//! where the words land, what is carried as the person leaves, and what is kept when it can't be written down.

mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use althar_client::dictation::{
    Dictates, Frame, Going, Microphone, Permission, Presence, Records, Refused, SettingsPane,
    Standing, Stopped,
};
use althar_contract::ErrorCode;
use althar_kit_composer::dictation_tray::DictationState;
use althar_window::navigation::Place;
use althar_window::shared::composer::drafts::{Drafts, draft_key};
use althar_window::shared::dictation::sessions::Phase;
use althar_window::shared::dictation::{Destination, Dictations, Voice, microphones};
use althar_window::state::Saved;
use futures_lite::future::{BoxedLocal, FutureExt as _};
use support::{Opened, opened};

const HERE: &str = "thread:th1";
const THERE: &str = "thread:th2";
const LOOSE: &str = draft_key::LOOSE;

/// Two seconds of something.
struct Heard {
    length: usize,
    told: Arc<Mutex<Vec<Option<String>>>>,
}

impl Records for Heard {
    fn peek(&self, from: usize) -> Vec<f32> {
        vec![0.; self.length.saturating_sub(from)]
    }
    fn stop(self: Box<Self>) -> Vec<f32> {
        vec![0.; self.length]
    }
    fn use_microphone(&self, chosen: Option<String>) {
        self.told.lock().unwrap().push(chosen);
    }
}

/// What a pass writes, or why it couldn't.
type Pass = Result<String, String>;

/// Dictation as the test says: how it stands, and what each pass is heard as, waiting where the test hasn't said.
struct Host {
    standing: RefCell<Standing>,
    says: (async_channel::Sender<Pass>, async_channel::Receiver<Pass>),
    going: RefCell<Vec<async_channel::Sender<Going>>>,
    frames: RefCell<Vec<async_channel::Sender<Frame>>>,
    there: RefCell<Vec<Microphone>>,
    refuses: RefCell<Option<Refused>>,
    told: Arc<Mutex<Vec<Option<String>>>>,
    recorded: RefCell<Vec<Option<String>>>,
    length: Cell<usize>,
    allows: Cell<bool>,
    log: RefCell<Vec<&'static str>>,
}

impl Dictates for Host {
    fn standing(&self) -> BoxedLocal<Standing> {
        let standing = self.standing.borrow().clone();
        async { standing }.boxed_local()
    }
    fn allow(&self) -> BoxedLocal<bool> {
        self.log.borrow_mut().push("allow");
        let allows = self.allows.get();
        async move { allows }.boxed_local()
    }
    fn microphones(&self) -> BoxedLocal<Vec<Microphone>> {
        let there = self.there.borrow().clone();
        async { there }.boxed_local()
    }
    fn download(&self) -> BoxedLocal<Result<(), String>> {
        self.log.borrow_mut().push("download");
        async { Ok(()) }.boxed_local()
    }
    fn cancel(&self) -> BoxedLocal<Result<(), String>> {
        self.log.borrow_mut().push("cancel");
        async { Ok(()) }.boxed_local()
    }
    fn remove(&self) -> BoxedLocal<Result<(), String>> {
        async { Ok(()) }.boxed_local()
    }
    fn prepare(&self) -> BoxedLocal<Result<(), String>> {
        self.log.borrow_mut().push("prepare");
        async { Ok(()) }.boxed_local()
    }
    fn transcribe(&self, _: Vec<f32>) -> BoxedLocal<Result<String, String>> {
        let says = self.says.1.clone();
        async move { says.recv().await.unwrap() }.boxed_local()
    }
    fn record(
        &self,
        chosen: Option<String>,
        frames: async_channel::Sender<Frame>,
    ) -> BoxedLocal<Result<Box<dyn Records>, Refused>> {
        self.recorded.borrow_mut().push(chosen);
        self.frames.borrow_mut().push(frames);
        let refused = self.refuses.borrow().clone();
        let heard = Heard {
            length: self.length.get(),
            told: self.told.clone(),
        };
        async move {
            match refused {
                Some(why) => Err(why),
                None => Ok(Box::new(heard) as Box<dyn Records>),
            }
        }
        .boxed_local()
    }
    fn open_settings(&self, pane: SettingsPane) -> BoxedLocal<bool> {
        (self.log.borrow_mut()).push(if pane == SettingsPane::Privacy {
            "privacy"
        } else {
            "sound"
        });
        async { true }.boxed_local()
    }
    fn listen(&self) -> async_channel::Receiver<Going> {
        let (tell, told) = async_channel::unbounded();
        self.going.borrow_mut().push(tell);
        told
    }
}

struct Test {
    window: Opened,
    host: Rc<Host>,
    saved: Saved,
    drafts: Drafts,
    all: Dictations,
}

fn test() -> Test {
    let window = opened();
    let saved = Saved::in_memory();
    let all = Dictations::of(&saved, &window.scope);
    let host = Rc::new(Host {
        standing: RefCell::new(Standing {
            microphone: Permission::Granted,
            model: Presence {
                ready: true,
                got: 600_000_000,
                size: 600_000_000,
            },
            model_name: "Parakeet",
            downloading: false,
            settings: true,
        }),
        says: async_channel::unbounded(),
        going: RefCell::default(),
        frames: RefCell::default(),
        there: RefCell::default(),
        refuses: RefCell::default(),
        told: Arc::default(),
        recorded: RefCell::default(),
        length: Cell::new(32_000),
        allows: Cell::new(true),
        log: RefCell::default(),
    });
    Test {
        drafts: Drafts::of(&saved, &window.scope),
        window,
        host,
        saved,
        all,
    }
}

impl Test {
    fn run(&self) {
        self.window.runtime.run();
    }

    /// The composer of `key`, whose lead is on its task.
    fn composer(&self, key: &str) -> Voice {
        let voice = Voice::new(&self.all, self.host.clone(), key, &self.window.scope);
        let thread = key.trim_start_matches("thread:").to_owned();
        let to = Destination {
            to: format!("To {thread}"),
            back: Some(Place::thread(&thread)),
            thread: Some((self.window.workspace.clone(), thread)),
            send: "Send to the lead".into(),
            take: "Move it to this task".into(),
        };
        voice.about(Some(to), Some((&self.window.workspace, "p1")));
        voice
    }

    fn loose(&self) -> Voice {
        let voice = Voice::loose(&self.all, self.host.clone(), LOOSE, &self.window.scope);
        let to = Destination {
            to: "Not placed yet".into(),
            back: None,
            thread: None,
            send: String::new(),
            take: String::new(),
        };
        voice.about(Some(to), None);
        voice
    }

    fn says(&self, text: &str) {
        self.host.says.0.try_send(Ok(text.into())).unwrap();
        self.run();
    }

    /// A pass that fails as often as it is tried.
    fn fails(&self) {
        for _ in 0..3 {
            self.host.says.0.try_send(Err("no".into())).unwrap();
        }
        self.run();
        self.window.runtime.adjust(400);
    }

    fn goes(&self, going: Going) {
        for tell in self.host.going.borrow().iter() {
            tell.try_send(going.clone()).unwrap();
        }
        self.run();
    }

    fn phase(&self, key: &str) -> Phase {
        self.all.session(key).phase
    }
}

#[test]
fn writes_at_the_caret_and_says_it_was_dictated() {
    let test = test();
    let voice = test.composer(HERE);
    let _shown = voice.show();
    test.drafts.set_text(HERE, |_| "Look at now.".into());
    voice.field().set(7, true);
    voice.press();
    test.run();
    assert_eq!(test.phase(HERE), Phase::Listening);
    voice.stop();
    assert_eq!(test.phase(HERE), Phase::Writing);
    test.says("the retry path");
    assert_eq!(test.phase(HERE), Phase::Idle);
    let draft = test.drafts.draft_of(HERE);
    assert_eq!(draft.text, "Look at the retry path now.");
    assert!(draft.dictated);
    // The caret goes after what was said; and there with it, nothing says it came while the person was away.
    assert_eq!(test.drafts.take_focus(HERE), Some(Some(22)));
    assert_eq!(test.all.session(HERE).arrived, None);
}

#[test]
fn shows_what_is_heard_as_it_is_said() {
    let test = test();
    let voice = test.composer(HERE);
    let _shown = voice.show();
    voice.press();
    test.run();
    let frame = Frame {
        level: 0.5,
        rms: 0.1,
        end: 17_000,
    };
    test.host.frames.borrow()[0].try_send(frame).unwrap();
    test.run();
    assert_eq!(test.all.session(HERE).levels.last(), Some(&0.5));
    test.says("Check the.");
    assert_eq!(test.all.session(HERE).interim, "Check the");
}

#[test]
fn a_tap_writes_nothing_and_nothing_is_kept_of_it() {
    let test = test();
    test.host.length.set(1000);
    let voice = test.composer(HERE);
    let shown = voice.show();
    voice.press();
    test.run();
    voice.stop();
    test.run();
    assert_eq!(test.phase(HERE), Phase::Idle);
    assert_eq!(test.drafts.text(HERE), "");
    drop(shown);
    assert_eq!(test.all.kept(), 0);
}

#[test]
fn offers_the_model_first_and_listens_once_it_is_here() {
    let test = test();
    {
        let mut standing = test.host.standing.borrow_mut();
        standing.model.ready = false;
        standing.model.got = 0;
        standing.microphone = Permission::Ask;
    }
    let voice = test.composer(HERE);
    let _shown = voice.show();
    voice.press();
    test.run();
    // Nothing comes down until the person says Download.
    let Some(DictationState::Offer { size }) = voice.tray() else {
        panic!("{:?}", voice.tray());
    };
    assert_eq!(size, "600 MB");
    assert!(test.host.log.borrow().is_empty());
    voice.accept();
    test.run();
    // The microphone is asked for first, so a no costs nothing.
    assert_eq!(*test.host.log.borrow(), ["allow", "download"]);
    for got in [100_000_000, 200_000_000] {
        test.window.runtime.adjust(1000);
        test.goes(Going::Progress {
            got,
            size: 600_000_000,
        });
    }
    let Some(DictationState::Downloading { got, left, .. }) = voice.tray() else {
        panic!("{:?}", voice.tray());
    };
    assert_eq!(got, "200 MB");
    assert!(left.is_some());
    // Put away, the microphone says how far it is.
    assert_eq!(voice.progress(), None);
    test.goes(Going::Downloaded);
    assert_eq!(test.phase(HERE), Phase::Listening);
    assert_eq!(voice.tray(), None);
}

#[test]
fn a_download_put_away_goes_on_and_doesnt_start_listening() {
    let test = test();
    test.host.standing.borrow_mut().model.ready = false;
    let voice = test.composer(HERE);
    let _shown = voice.show();
    voice.accept();
    test.run();
    voice.press();
    test.run();
    voice.press();
    test.run();
    voice.dismiss();
    test.goes(Going::Progress {
        got: 300_000_000,
        size: 600_000_000,
    });
    assert_eq!(voice.tray(), None);
    assert_eq!(voice.progress(), Some(0.5));
    test.goes(Going::Downloaded);
    assert_eq!(test.phase(HERE), Phase::Idle);
}

#[test]
fn says_why_a_download_stopped_and_carries_it_on() {
    let test = test();
    test.host.standing.borrow_mut().model.ready = false;
    let voice = test.composer(HERE);
    let _shown = voice.show();
    voice.accept();
    test.run();
    let size = 600_000_000;
    let got = 300_000_000;
    let why = Stopped::Network;
    test.goes(Going::Stopped { why, got, size });
    let stopped = Some(DictationState::Stopped {
        got: "300 MB".into(),
        size: "600 MB".into(),
        progress: 0.5,
    });
    assert_eq!(voice.tray(), stopped);
    // Put away, it is still there to say so.
    voice.dismiss();
    assert_eq!(voice.tray(), stopped);
    voice.retry();
    test.run();
    assert_eq!(*test.host.log.borrow(), ["download", "download"]);
    let why = Stopped::Space {
        need: 2_000_000_000,
        free: 1_000_000,
    };
    test.goes(Going::Stopped { why, got, size });
    assert_eq!(
        voice.tray(),
        Some(DictationState::NoRoom {
            need: "2.0 GB".into(),
            free: "1 MB".into(),
        })
    );
    voice.cancel_download();
    test.goes(Going::Cancelled);
    assert_eq!(voice.tray(), None);
}

#[test]
fn says_what_a_refused_microphone_needs() {
    let test = test();
    test.host.standing.borrow_mut().microphone = Permission::Denied;
    let voice = test.composer(HERE);
    let _shown = voice.show();
    voice.press();
    test.run();
    assert_eq!(voice.tray(), Some(DictationState::Denied));
    voice.open_settings();
    voice.dismiss();
    test.host.standing.borrow_mut().microphone = Permission::Granted;
    *test.host.refuses.borrow_mut() = Some(Refused::Missing);
    voice.press();
    test.run();
    assert_eq!(voice.tray(), Some(DictationState::NoMicrophone));
    voice.open_settings();
    // Its tray says so; the next press tries again.
    *test.host.refuses.borrow_mut() = None;
    voice.press();
    test.run();
    assert_eq!(voice.tray(), None);
    assert_eq!(test.phase(HERE), Phase::Listening);
    let log = test.host.log.borrow();
    assert!(log.contains(&"privacy") && log.contains(&"sound"));
}

#[test]
fn keeps_what_couldnt_be_written_down_to_try_again() {
    let test = test();
    let voice = test.composer(HERE);
    let _shown = voice.show();
    voice.press();
    test.run();
    test.window.runtime.adjust(3000);
    voice.stop();
    test.fails();
    let failed = Some(DictationState::Failed {
        said: Some("0:03".into()),
    });
    assert_eq!(voice.tray(), failed);
    // It goes only by Throw it away, or written down.
    assert!(!voice.dismissable());
    // Another that fails joins it, as one to try again.
    voice.press();
    test.run();
    voice.stop();
    test.fails();
    let kept = test.all.session(HERE);
    assert_eq!(kept.failed.unwrap().samples.len(), 64_000);
    voice.retry();
    test.says("All of it.");
    assert_eq!(test.drafts.text(HERE), "All of it.");
    assert_eq!(voice.tray(), None);
}

#[test]
fn escape_throws_away_what_a_composer_on_screen_hears_and_never_what_is_carried() {
    let test = test();
    let voice = test.composer(HERE);
    let shown = voice.show();
    assert!(!test.all.escape());
    voice.press();
    test.run();
    // In the list of microphones it closes the list.
    voice.inputs_open(true);
    assert!(!test.all.escape());
    voice.inputs_open(false);
    assert!(test.all.escape());
    assert_eq!(test.phase(HERE), Phase::Idle);
    voice.press();
    test.run();
    drop(shown);
    assert!(!test.all.escape());
    assert_eq!(test.phase(HERE), Phase::Listening);
}

#[test]
fn carries_what_is_said_as_the_person_leaves_and_notes_it_when_they_are_back() {
    let test = test();
    let voice = test.composer(HERE);
    let shown = voice.show();
    voice.press();
    test.run();
    assert_eq!(test.all.carrying().key, None);
    drop(shown);
    let carrying = test.all.carrying();
    assert_eq!(carrying.key.as_deref(), Some(HERE));
    assert_eq!(carrying.here, None);
    assert_eq!(test.phase(HERE), Phase::Listening);
    test.all.shortcut_down();
    test.says("Check the retry path.");
    assert_eq!(test.drafts.text(HERE), "Check the retry path.");
    // Back at its composer, nothing is carried, and it says the words came meanwhile.
    let _shown = voice.show();
    assert_eq!(test.all.carrying().key, None);
    assert_eq!(
        test.all.session(HERE).arrived.as_deref(),
        Some("Check the retry path.")
    );
}

#[test]
fn a_composer_that_comes_or_goes_is_heard_only_over_what_is_carried() {
    let test = test();
    let told = Rc::new(Cell::new(0));
    let counts = told.clone();
    let _hears = test.all.listen(None, move || counts.set(counts.get() + 1));
    let (here, there) = (test.composer(HERE), test.composer(THERE));
    let shown = here.show();
    drop(there.show());
    assert_eq!(told.get(), 0, "nothing is carried");
    here.press();
    test.run();
    drop(shown);
    let heard = told.get();
    let there = there.show();
    assert_eq!(told.get(), heard + 1, "it is carried over this one now");
    drop(there);
    assert_eq!(told.get(), heard + 2, "and over none");
}

#[test]
fn moves_into_another_tasks_composer_after_what_is_there() {
    let test = test();
    let (here, there) = (test.composer(HERE), test.composer(THERE));
    let shown = here.show();
    here.press();
    test.run();
    drop(shown);
    let _there = there.show();
    here.stop();
    test.says("Check the retry path.");
    test.drafts.set_text(THERE, |_| "First.\n".into());
    test.all.move_to(HERE, THERE);
    let moved = test.drafts.draft_of(THERE);
    assert_eq!(moved.text, "First.\n\nCheck the retry path.");
    assert!(moved.dictated);
    assert_eq!(test.drafts.text(HERE), "");
    assert_eq!(test.all.carrying().key, None);
}

#[test]
fn sends_what_is_carried_once_and_gives_it_back_where_it_didnt_go() {
    let test = test();
    test.window
        .calls
        .refuse("Send", ErrorCode::Unknown("no".into()));
    let voice = test.composer(HERE);
    let shown = voice.show();
    voice.press();
    test.run();
    drop(shown);
    voice.stop();
    test.says("Check it.");
    let failed = Rc::new(Cell::new(false));
    let fails = failed.clone();
    test.all.send(HERE, move || fails.set(true));
    test.all.send(HERE, || {});
    // Out of its draft while it goes.
    assert_eq!(test.drafts.text(HERE), "");
    test.drafts.set_text(HERE, |_| "Meanwhile.".into());
    test.run();
    assert!(failed.get());
    let draft = test.drafts.draft_of(HERE);
    assert_eq!(draft.text, "Check it.\n\nMeanwhile.");
    assert!(draft.dictated);
    assert!(test.all.carrying().key.is_some());
    test.window.calls.accept("Send");
    test.all.send(HERE, || {});
    test.run();
    assert_eq!(test.all.carrying().key, None);
    let made = test.window.calls.made();
    let sends: Vec<_> = made.iter().filter(|made| made.tag == "Send").collect();
    assert_eq!(sends.len(), 2);
    assert_eq!(sends[1].payload["body"], "Check it.\n\nMeanwhile.");
    assert_eq!(sends[1].payload["disposition"], "after_current");
    assert_eq!(sends[1].payload["dictated"], true);
}

#[test]
fn one_thread_listens_at_a_time() {
    let test = test();
    let (here, there) = (test.composer(HERE), test.composer(THERE));
    let shown = here.show();
    here.press();
    test.run();
    drop(shown);
    let _there = there.show();
    there.press();
    test.run();
    // Starting in another writes down what the first heard.
    assert_eq!(test.phase(HERE), Phase::Writing);
    assert_eq!(test.phase(THERE), Phase::Listening);
}

#[test]
fn the_shortcut_is_the_composers_with_the_caret_and_the_windows_anywhere_else() {
    let test = test();
    let loose = test.loose();
    let _over = loose.show();
    let voice = test.composer(HERE);
    let _shown = voice.show();
    voice.field().set(0, true);
    test.all.shortcut_down();
    test.run();
    assert_eq!(test.phase(HERE), Phase::Listening);
    assert_eq!(test.all.carrying().key, None);
    test.all.shortcut_down();
    test.says("Here.");
    assert_eq!(test.drafts.text(HERE), "Here.");
    // The caret elsewhere: the window's own, carried from the first word, the composer untouched.
    voice.field().set(0, false);
    test.all.shortcut_down();
    test.run();
    assert_eq!(test.all.carrying().key.as_deref(), Some(LOOSE));
    test.all.shortcut_down();
    test.says("Anywhere.");
    assert_eq!(test.drafts.text(HERE), "Here.");
    assert_eq!(test.drafts.text(LOOSE), "Anywhere.");
    test.all.place_loose(&draft_key::coordinator("p1"));
    let placed = test.drafts.draft_of(&draft_key::coordinator("p1"));
    assert_eq!(placed.text, "Anywhere.");
    assert!(placed.dictated);
    assert_eq!(test.drafts.text(LOOSE), "");
    assert_eq!(test.all.carrying().key, None);
}

#[test]
fn held_down_the_shortcut_stops_as_it_is_let_go() {
    let test = test();
    let voice = test.composer(HERE);
    let _shown = voice.show();
    test.all.shortcut_down();
    test.run();
    test.window.runtime.adjust(100);
    test.all.shortcut_up();
    // A press: it goes on.
    assert_eq!(test.phase(HERE), Phase::Listening);
    test.all.shortcut_down();
    test.says("One.");
    test.all.shortcut_down();
    test.run();
    test.window.runtime.adjust(600);
    test.all.shortcut_up();
    assert_eq!(test.phase(HERE), Phase::Writing);
}

#[test]
fn what_was_said_from_anywhere_stays_when_a_second_recording_comes_to_nothing() {
    let test = test();
    let loose = test.loose();
    let _over = loose.show();
    test.all.shortcut_down();
    test.run();
    test.all.shortcut_down();
    test.says("First.");
    test.all.shortcut_down();
    test.run();
    test.all.shortcut_down();
    test.says("");
    assert_eq!(test.drafts.text(LOOSE), "First.");
    assert_eq!(test.all.carrying().key.as_deref(), Some(LOOSE));
    // Nor when it fails to be written, and is thrown away.
    test.all.shortcut_down();
    test.run();
    test.all.shortcut_down();
    test.fails();
    test.all.discard(LOOSE);
    assert_eq!(test.all.carrying().key.as_deref(), Some(LOOSE));
    test.all.throw(LOOSE);
    assert_eq!(test.drafts.text(LOOSE), "");
    assert_eq!(test.all.carrying().key, None);
}

#[test]
fn hears_the_microphone_chosen_where_it_is_there() {
    let test = test();
    let one = |id: &str, label: &str| Microphone {
        id: id.into(),
        label: label.into(),
    };
    *test.host.there.borrow_mut() = vec![one("a", "Built in"), one("b", "Desk")];
    let voice = test.composer(HERE);
    let _shown = voice.show();
    voice.press();
    test.run();
    assert_eq!(*test.host.recorded.borrow(), [None]);
    assert_eq!(voice.inputs().0.len(), 2);
    // Chosen while listening, it goes on from the new one, and is kept for next time.
    voice.choose_input(Some("b"));
    assert_eq!(*test.host.told.lock().unwrap(), [Some("b".to_owned())]);
    assert_eq!(voice.inputs().1.as_deref(), Some("b"));
    assert_eq!(microphones::chosen(&test.saved), Some(one("b", "Desk")));
    // Named the same under another id (another launch's, or Electron's), it is the one.
    let there = [one("c", "Desk")];
    let chosen = one("b", "Desk");
    assert_eq!(
        microphones::to_use(Some(&chosen), &there).as_deref(),
        Some("c")
    );
    assert_eq!(
        microphones::to_use(Some(&chosen), &there[..0]).as_deref(),
        Some("b")
    );
    assert_eq!(microphones::to_use(None, &there), None);
}

#[test]
fn spells_the_projects_names_as_its_code_does() {
    let test = test();
    (test.window.calls).answer("GetVocabulary", |_| Ok(serde_json::json!(["RefundLedger"])));
    let voice = test.composer(HERE);
    let _shown = voice.show();
    voice.press();
    test.run();
    voice.stop();
    test.says("Open the refund ledger.");
    assert_eq!(test.drafts.text(HERE), "Open the RefundLedger.");
}
