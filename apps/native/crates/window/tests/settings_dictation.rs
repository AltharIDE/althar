//! Dictation's settings (`dictationSettings.test.tsx`): the microphone chosen, kept across launches; whether the system
//! lets Althar, read again as the window comes back; and the model on disk, its download shown and Remove busy from the
//! press.

mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::dictation::{
    Dictates, Frame, Going, Microphone, Permission, Presence, Records, Refused, SettingsPane,
    Standing,
};
use althar_window::features::settings::dictation_settings::DictationSettingsModel;
use althar_window::shared::dictation::microphones::chosen;
use althar_window::state::Saved;
use futures_lite::future::{BoxedLocal, FutureExt as _};

use support::opened;

struct Host {
    standing: RefCell<Standing>,
    there: RefCell<Vec<Microphone>>,
    refuses: Cell<bool>,
    going: RefCell<Vec<async_channel::Sender<Going>>>,
    opened: RefCell<Vec<SettingsPane>>,
}

impl Host {
    fn new(got: u64) -> Rc<Host> {
        let named = |id: &str, label: &str| Microphone {
            id: id.into(),
            label: label.into(),
        };
        Rc::new(Host {
            standing: RefCell::new(Standing {
                microphone: Permission::Denied,
                model: Presence {
                    ready: got == 670,
                    got,
                    size: 670,
                },
                model_name: "Parakeet",
                downloading: false,
                settings: true,
            }),
            there: RefCell::new(vec![named("one", "Built-in"), named("two", "Desk")]),
            refuses: Cell::new(false),
            going: RefCell::default(),
            opened: RefCell::default(),
        })
    }

    fn say(&self, going: &Going) {
        for one in self.going.borrow().iter() {
            one.try_send(going.clone()).unwrap();
        }
    }
}

impl Dictates for Host {
    fn standing(&self) -> BoxedLocal<Standing> {
        let standing = self.standing.borrow().clone();
        async { standing }.boxed_local()
    }
    fn allow(&self) -> BoxedLocal<bool> {
        async { false }.boxed_local()
    }
    fn microphones(&self) -> BoxedLocal<Vec<Microphone>> {
        let there = self.there.borrow().clone();
        async { there }.boxed_local()
    }
    fn download(&self) -> BoxedLocal<Result<(), String>> {
        async { Ok(()) }.boxed_local()
    }
    fn cancel(&self) -> BoxedLocal<Result<(), String>> {
        async { Ok(()) }.boxed_local()
    }
    fn remove(&self) -> BoxedLocal<Result<(), String>> {
        let refuses = self.refuses.get();
        if !refuses {
            self.standing.borrow_mut().model = Presence {
                ready: false,
                got: 0,
                size: 670,
            };
            self.say(&Going::Removed);
        }
        async move { if refuses { Err("busy".into()) } else { Ok(()) } }.boxed_local()
    }
    fn prepare(&self) -> BoxedLocal<Result<(), String>> {
        async { Ok(()) }.boxed_local()
    }
    fn transcribe(&self, _: Vec<f32>) -> BoxedLocal<Result<String, String>> {
        async { Ok(String::new()) }.boxed_local()
    }
    fn record(
        &self,
        _: Option<String>,
        _: async_channel::Sender<Frame>,
    ) -> BoxedLocal<Result<Box<dyn Records>, Refused>> {
        async { Err(Refused::Missing) }.boxed_local()
    }
    fn open_settings(&self, pane: SettingsPane) -> BoxedLocal<bool> {
        self.opened.borrow_mut().push(pane);
        async { true }.boxed_local()
    }
    fn listen(&self) -> async_channel::Receiver<Going> {
        let (tell, told) = async_channel::unbounded();
        self.going.borrow_mut().push(tell);
        told
    }
}

#[test]
fn hears_the_microphone_chosen_and_keeps_it() {
    let on = opened();
    let saved = Saved::in_memory();
    let model = DictationSettingsModel::new(Host::new(670), saved.clone(), &on.scope);
    assert_eq!(model.standing(), None);
    on.runtime.run();
    assert_eq!(model.microphones().1, None);
    model.choose(Some("two"));
    assert_eq!(model.microphones().1.as_deref(), Some("two"));
    assert_eq!(chosen(&saved).unwrap().label, "Desk");
    model.choose(None);
    assert_eq!((model.microphones().1, chosen(&saved)), (None, None));
}

#[test]
fn reads_the_permission_again_as_the_window_comes_back_from_the_systems_settings() {
    let on = opened();
    let saved = Saved::in_memory();
    let host = Host::new(670);
    let model = DictationSettingsModel::new(host.clone(), saved.clone(), &on.scope);
    on.runtime.run();
    assert_eq!(model.standing().unwrap().microphone, Permission::Denied);
    model.open_settings();
    assert_eq!(*host.opened.borrow(), [SettingsPane::Privacy]);
    host.standing.borrow_mut().microphone = Permission::Granted;
    model.read();
    on.runtime.run();
    assert_eq!(model.standing().unwrap().microphone, Permission::Granted);
}

#[test]
fn removes_the_model_and_says_so_where_it_couldnt() {
    let on = opened();
    let saved = Saved::in_memory();
    let host = Host::new(670);
    let model = DictationSettingsModel::new(host.clone(), saved.clone(), &on.scope);
    on.runtime.run();
    host.refuses.set(true);
    model.remove();
    assert!(model.removing());
    on.runtime.run();
    assert!(!model.removing() && model.failed());
    assert!(model.standing().unwrap().model.ready);
    host.refuses.set(false);
    model.remove();
    assert!(!model.failed());
    on.runtime.run();
    assert!(!model.removing() && !model.failed());
    assert_eq!(model.standing().unwrap().model.got, 0);
}

#[test]
fn shows_a_download_that_starts_while_it_is_open_and_how_far_it_is() {
    let on = opened();
    let saved = Saved::in_memory();
    let host = Host::new(0);
    let model = DictationSettingsModel::new(host.clone(), saved.clone(), &on.scope);
    on.runtime.run();
    assert!(!model.standing().unwrap().downloading);
    host.standing.borrow_mut().downloading = true;
    host.say(&Going::Progress { got: 10, size: 670 });
    on.runtime.run();
    assert!(model.standing().unwrap().downloading);
    host.say(&Going::Progress {
        got: 300,
        size: 670,
    });
    on.runtime.run();
    assert_eq!(model.standing().unwrap().model.got, 300);
}

#[test]
fn lists_a_microphone_plugged_in_while_it_shows() {
    let on = opened();
    let host = Host::new(670);
    let model = DictationSettingsModel::new(host.clone(), Saved::in_memory(), &on.scope);
    model.set_shown(true);
    on.runtime.run();
    let before = model.microphones().0.len();
    host.there.borrow_mut().push(Microphone {
        id: "three".into(),
        label: "Headset".into(),
    });
    on.runtime.adjust(3_100);
    on.runtime.run();
    assert_eq!(model.microphones().0.len(), before + 1);
    // Hidden, it looks no more.
    model.set_shown(false);
    host.there.borrow_mut().pop();
    on.runtime.adjust(10_000);
    on.runtime.run();
    assert_eq!(model.microphones().0.len(), before + 1);
}
