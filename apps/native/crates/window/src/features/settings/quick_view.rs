//! Althar's quick settings (`QuickSettings.tsx`), from the gear at the end of the window's bar, on every screen: the kit's
//! Control Center, holding only what is changed often. Round switches for keeping this computer awake while work runs,
//! notifications, their sound, and how hard it works in the bar; under them, how many agents work at once, on a track of
//! its own, which says at the number when fewer may work for now, and why. In the foot, which Althar this is with Report a
//! problem under it, and All settings, which opens the Settings tab; a card's name opens it at that card's section.
//!
//! Not ported: What's new in the window (Althar's own page), so its release notes open in the browser.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::Workspace;
use althar_contract::{NoPayload, Places, calls};
use althar_kit::css::{Module, el};
use althar_kit::foundations::IconName;
use althar_kit::foundations::keys::{chord, keys, mod_key};
use althar_kit::primitives::{
    Button, ButtonSize, IconButton, IconButtonSize, LinkButton, Problem, ProblemSize,
};

use althar_kit_setup::control_center::{ControlCenter, ControlPart};
use althar_kit_setup::{
    AgentsAtOnce, AgentsAtOnceProps, AppVersion, AppVersionProps, AtOnceMachine, FewerForNow,
};
use althar_words::words;
use gpui_kit::{
    App, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render, Task, Window,
};

use super::choices::{Choices, alike};
use super::page::round_cards;
use super::sections_view::{CHANGELOG, MOST_AT_ONCE};
use crate::features::report::words::About;
use crate::host::Hosted;
use crate::model::{Scope, State, Task as Work};
use crate::shared::window::preferences::{PreferenceStore, PreferencesModel};
use crate::views::live::{Live, scope};
use crate::views::{Goes, Going};

static STYLES: Module = Module::new("renderer/features/settings/setting/Settings.module.css");

/// How often the agents at work are read again while the panel shows, in milliseconds.
const EVERY: u64 = 3_000;

/// Opened or closed: the window's bar draws it.
pub struct Moved;

pub struct QuickSettings {
    workspace: Rc<Workspace>,
    host: Hosted,
    goes: Goes,
    preferences: PreferencesModel,
    choices: Rc<Choices>,
    open: bool,
    /// It was left for a dialog or the Settings tab, which has the focus from there.
    left: Rc<Cell<bool>>,
    places: State<Option<Places>>,
    reading: RefCell<Option<Work>>,
    scope: Scope,
    _telling: Task<()>,
}

impl EventEmitter<Moved> for QuickSettings {}

impl QuickSettings {
    pub fn new(
        live: &Entity<Live>,
        host: Hosted,
        store: &Rc<PreferenceStore>,
        goes: Goes,
        cx: &mut Context<QuickSettings>,
    ) -> QuickSettings {
        let workspace = live.read(cx).workspace().clone();
        let (scope, _telling) = scope(&workspace, cx);
        QuickSettings {
            preferences: PreferencesModel::new(store, &scope),
            choices: Rc::new(Choices::new(workspace.clone(), &scope)),
            open: false,
            left: Rc::default(),
            places: State::new(None, &scope),
            reading: RefCell::default(),
            workspace,
            host,
            goes,
            scope,
            _telling,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens it, or puts it away. How many agents work now is read while it shows, and never otherwise.
    pub fn set_open(&mut self, open: bool, cx: &mut Context<QuickSettings>) {
        if open == self.open {
            return;
        }
        self.open = open;
        if open {
            self.left.set(false);
        }
        let reading = open.then(|| {
            let (scope, workspace) = (self.scope.clone(), self.workspace.clone());
            let places = self.places.clone();
            self.scope.spawn(async move {
                loop {
                    // One that isn't read, as an older Althar has none, says nothing.
                    let read = workspace.calls().call::<calls::GetPlaces>(NoPayload).await;
                    if let Ok(read) = read {
                        places.set(Some(read));
                    }
                    scope.sleep(EVERY).await;
                }
            })
        });
        *self.reading.borrow_mut() = reading;
        if !open {
            self.places.set(None);
        }
        cx.emit(Moved);
        cx.notify();
    }

    /// Fewer may work for now than the person's number, and why.
    fn fewer(&self) -> Option<FewerForNow> {
        let places = self.places.cloned()?;
        let why = places.why.filter(|_| places.at_once < places.configured)?;
        Some(FewerForNow {
            at_once: u32::try_from(places.at_once).ok()?,
            why: alike(&why)?,
        })
    }

    /// Puts the panel away, then goes where a press leads.
    fn leaves(
        &self,
        going: Going,
        cx: &Context<QuickSettings>,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let (me, goes) = (cx.entity().downgrade(), self.goes.clone());
        let left = self.left.clone();
        move |_, cx| {
            left.set(true);
            let _ = me.update(cx, |this, cx| this.set_open(false, cx));
            goes.tell(going.clone(), cx);
        }
    }

    fn at_once(&self) -> Option<ControlPart> {
        let settings = self.choices.settings()?;
        let at_once = &settings.agents_at_once;
        let count = |count| -> u32 { alike(&count).unwrap_or(1) };
        let choices = self.choices.clone();
        Some(
            ControlPart::sheet().child(
                AgentsAtOnce::new(
                    "quick-at-once",
                    AgentsAtOnceProps {
                        count: count(at_once.count),
                        own: Some(at_once.own.is_some()),
                        machine: AtOnceMachine {
                            count: count(at_once.machine.count),
                            memory: at_once.machine.memory as f64,
                            cores: at_once.machine.cores as f64,
                        },
                        most: MOST_AT_ONCE,
                        fewer: self.fewer(),
                        compact: true,
                        disabled: !self.choices.takes::<calls::SetAgentsAtOnce>(),
                    },
                )
                .on_change(move |count, _, _| choices.set_at_once(count)),
            ),
        )
    }

    fn foot(&self, cx: &Context<QuickSettings>) -> ControlPart {
        let t = &words().app.settings.setting;
        let report = self.leaves(Going::Report(About::Asked), cx);
        let all = self.leaves(Going::OpenSettings(None), cx);
        let mut start = ControlPart::foot_start();
        if let Some(version) = self.host.app_version() {
            start = start.child(AppVersion::new(
                "quick-version",
                AppVersionProps {
                    version: version.into(),
                    notes: Some(CHANGELOG.into()),
                },
            ));
        }
        start = start.child(
            LinkButton::new("quick-report", t.report)
                .on_click(move |_, window, cx| report(window, cx)),
        );
        ControlPart::foot().child(start).child(
            Button::new("quick-all", t.all)
                .size(ButtonSize::Small)
                .icon(IconName::Gear)
                .kbd(chord(&[keys().r#mod, keys().shift, ","]))
                .on_click(move |_, window, cx| all(window, cx)),
        )
    }
}

impl Render for QuickSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<QuickSettings>) -> impl IntoElement {
        let t = &words().app.settings.setting;
        let me = cx.entity().downgrade();
        let gear = IconButton::new("quick-gear", IconName::Gear, t.gear)
            .kbd(mod_key(","))
            .size(IconButtonSize::Small);
        let mut panel = ControlCenter::new("quick-settings", gear)
            .label(t.quick)
            .open(self.open)
            .return_focus({
                let left = self.left.clone();
                move |_| !left.get()
            })
            .on_open_change(move |open, _, cx| {
                let _ = me.update(cx, |this, cx| this.set_open(open, cx));
            });
        if !self.open {
            return panel;
        }
        let (away, goes) = (cx.entity().downgrade(), self.goes.clone());
        let left = self.left.clone();
        let mut quick = el(&STYLES, "quick").element(round_cards(
            &self.preferences,
            &self.host,
            false,
            Rc::new(move |section, cx| {
                left.set(true);
                let _ = away.update(cx, |this, cx| this.set_open(false, cx));
                goes.tell(Going::OpenSettings(Some(section.to_owned())), cx);
            }),
        ));
        if self.preferences.failed() {
            quick = quick.child(
                el(&STYLES, "failed")
                    .styling(Problem::new("quick-failed", t.failed).size(ProblemSize::Small)),
            );
        }
        if let Some(sheet) = self.at_once() {
            quick = quick.element(sheet);
        }
        panel = panel.child(quick).child(self.foot(cx));
        panel
    }
}
