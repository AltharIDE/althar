//! The plain settings: keeping the computer awake, what Althar notifies of and with what sound, whether the system
//! lets it, and what it sends home (usage, crash reports).

use std::rc::Rc;

use althar_kit::{
    css::{El, el},
    foundations::{Icon, IconName, device::device},
    observe::ObservePart as _,
    primitives::{
        Button, ButtonSize, GivesWidthUp, IconButton, IconButtonSize, LinkButton, Problem,
        ProblemSize, Provide, Select, SelectOption, Switch,
    },
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, SharedString, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use super::{
    STYLES,
    rows::{SettingRow, SettingRows, SettingSwitch},
};
use crate::{
    said::{Bit, Said},
    setting_parts::in_settings_page,
};

/// What a switch of these settings tells: on or off.
pub type Toggle = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A fragment of rows drawn where nothing lays its rows out: one under another.
fn standing(rows: impl SettingRows, window: &mut Window, cx: &mut App) -> El {
    El::new().children(Box::new(rows).rows(in_settings_page(), window, cx))
}

/// Whether Althar keeps this computer from sleeping while work runs, and, in a well under it, whether on battery as
/// well; where the system wouldn't let it, said under the switch while it is on.
#[derive(IntoElement)]
pub struct KeepAwake {
    id: ElementId,
    on: bool,
    on_battery: bool,
    /// The system wouldn't hold this computer awake when last asked: said in the note's place while it is on.
    refused: bool,
    on_change: Option<Toggle>,
    on_battery_change: Option<Toggle>,
}

impl KeepAwake {
    pub fn new(id: impl Into<ElementId>, on: bool, on_battery: bool) -> KeepAwake {
        KeepAwake {
            id: id.into(),
            on,
            on_battery,
            refused: false,
            on_change: None,
            on_battery_change: None,
        }
    }

    pub fn refused(mut self, refused: bool) -> KeepAwake {
        self.refused = refused;
        self
    }

    pub fn on_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> KeepAwake {
        self.on_change = Some(Rc::new(on));
        self
    }

    pub fn on_battery_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> KeepAwake {
        self.on_battery_change = Some(Rc::new(on));
        self
    }
}

impl SettingRows for KeepAwake {
    fn rows(self: Box<Self>, page: bool, window: &mut Window, cx: &mut App) -> Vec<El> {
        let t = words().kit.setup.keep_awake(device().this);
        let id = self.id;
        let described: SharedString = match self.on && self.refused {
            true => t.refused.clone().into(),
            false => t.note.clone().into(),
        };
        let note: Said = match self.on && self.refused {
            true => Said::element(
                Problem::new((id.clone(), "refused"), SharedString::from(t.refused))
                    .size(ProblemSize::Small),
            ),
            false => t.note.into(),
        };
        // On a settings page, on battery is a row of its own under it, named whole so it reads without the one
        // above; it waits on it.
        if page {
            return vec![
                SettingSwitch::build(
                    (id.clone(), "awake"),
                    t.title,
                    self.on,
                    false,
                    self.on_change,
                )
                .note(note)
                .described(described)
                .into_el(page, window, cx),
                SettingSwitch::build(
                    (id, "battery"),
                    t.battery_row,
                    self.on_battery,
                    !self.on,
                    self.on_battery_change,
                )
                .note(t.battery_note)
                .into_el(page, window, cx),
            ];
        }
        let well = el(&STYLES, "well")
            .when(!self.on, |well| well.class(&STYLES, "wellOff"))
            .id((id.clone(), "well"))
            .on(div().id((id.clone(), "well")))
            // Named as the web's motion names it, by its class: it dims while keeping awake is off.
            .finish(|well| well.part("well").into_any_element())
            .element(SettingSwitch::build(
                (id.clone(), "battery"),
                t.battery,
                self.on_battery,
                !self.on,
                self.on_battery_change,
            ));
        vec![
            SettingSwitch::build((id, "awake"), t.title, self.on, false, self.on_change)
                .note(note)
                .described(described)
                .glyph(Icon::new(IconName::Cup).size(15.))
                .under(well)
                .into_el(page, window, cx),
        ]
    }
}

impl RenderOnce for KeepAwake {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        standing(self, window, cx)
    }
}

/// What Althar notifies of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct NotifyChoices {
    /// A call waits on them: a permission, a plan, a question.
    pub calls: bool,
    /// A task is ready for them to look at.
    pub ready: bool,
    /// Work stopped and couldn't start again.
    pub stopped: bool,
    /// How many wait, on the Dock icon.
    pub badge: bool,
}

type Notify = Rc<dyn Fn(&'static str, bool, &mut Window, &mut App)>;

/// What Althar tells the person of while they are elsewhere: a switch for each kind.
#[derive(IntoElement)]
pub struct NotificationSettings {
    id: ElementId,
    value: NotifyChoices,
    /// Whether the system can carry a count on the app's icon; without one (Windows), no such row.
    count: bool,
    /// That row's words, where the consumer says what the system calls the icon.
    badge: Option<SharedString>,
    on_change: Option<Notify>,
}

impl NotificationSettings {
    pub fn new(id: impl Into<ElementId>, value: NotifyChoices) -> NotificationSettings {
        NotificationSettings {
            id: id.into(),
            value,
            count: true,
            badge: None,
            on_change: None,
        }
    }

    pub fn count(mut self, count: bool) -> NotificationSettings {
        self.count = count;
        self
    }

    /// The count's own words: Count them on the launcher icon.
    pub fn badge(mut self, badge: impl Into<SharedString>) -> NotificationSettings {
        self.badge = Some(badge.into());
        self
    }

    /// Hears a choice change, by its key (`calls`, `ready`, `stopped`, `badge`).
    pub fn on_change(
        mut self,
        on: impl Fn(&'static str, bool, &mut Window, &mut App) + 'static,
    ) -> NotificationSettings {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl SettingRows for NotificationSettings {
    fn rows(self: Box<Self>, page: bool, window: &mut Window, cx: &mut App) -> Vec<El> {
        let t = &words().kit.setup.notification_settings;
        let (id, value, on_change) = (self.id, self.value, self.on_change);
        let mut row =
            |key: &'static str, title: SharedString, note: Option<&'static str>, on: bool| {
                let on_change = on_change.clone();
                let mut row = SettingSwitch::build(
                    (id.clone(), key),
                    title,
                    on,
                    false,
                    on_change.map(|on_change| {
                        Rc::new(move |on: bool, window: &mut Window, cx: &mut App| {
                            on_change(key, on, window, cx)
                        }) as Toggle
                    }),
                );
                if let Some(note) = note {
                    row = row.note(note);
                }
                row.into_el(page, window, cx)
            };
        let mut rows = vec![
            row("calls", t.calls.into(), Some(t.calls_note), value.calls),
            row("ready", t.ready.into(), None, value.ready),
            row("stopped", t.stopped.into(), None, value.stopped),
        ];
        if self.count {
            let badge = self.badge.unwrap_or_else(|| t.badge.into());
            rows.push(row("badge", badge, None, value.badge));
        }
        rows
    }
}

impl RenderOnce for NotificationSettings {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        standing(self, window, cx)
    }
}

/// Whether the system lets Althar notify.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotifyPermission {
    Allowed,
    Denied,
    #[default]
    Unknown,
}

type Do = Rc<dyn Fn(&mut Window, &mut App)>;

/// Whether the system lets Althar notify, said plainly, with a way to its settings where it doesn't, and a test.
#[derive(IntoElement)]
pub struct NotificationPermission {
    id: ElementId,
    permission: NotifyPermission,
    words: Option<NotificationWords>,
    /// One was sent from here: the button offers another.
    sent: bool,
    on_open_settings: Option<Do>,
    on_test: Option<Do>,
}

/// What the row says of its system: a Mac's words are its own, another's are given.
#[derive(Clone, Copy, Debug)]
pub struct NotificationWords {
    pub denied: &'static str,
    pub unknown: &'static str,
    pub open_settings: &'static str,
}

impl NotificationPermission {
    /// The words of another system than a Mac.
    pub fn words(mut self, words: NotificationWords) -> NotificationPermission {
        self.words = Some(words);
        self
    }

    pub fn new(id: impl Into<ElementId>, permission: NotifyPermission) -> NotificationPermission {
        NotificationPermission {
            id: id.into(),
            permission,
            words: None,
            sent: false,
            on_open_settings: None,
            on_test: None,
        }
    }

    pub fn sent(mut self, sent: bool) -> NotificationPermission {
        self.sent = sent;
        self
    }

    /// Opens the system's notification settings; absent where there are none to open.
    pub fn on_open_settings(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> NotificationPermission {
        self.on_open_settings = Some(Rc::new(on));
        self
    }

    /// Sends a notification now, as Althar's would.
    pub fn on_test(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> NotificationPermission {
        self.on_test = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for NotificationPermission {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.row().into_el(in_settings_page(), window, cx)
    }
}

impl SettingRows for NotificationPermission {
    fn rows(self: Box<Self>, page: bool, window: &mut Window, cx: &mut App) -> Vec<El> {
        vec![self.row().into_el(page, window, cx)]
    }
}

impl NotificationPermission {
    /// Its row.
    fn row(self) -> SettingRow {
        let t = &words().kit.setup.notification_permission;
        let own = self.words.unwrap_or(NotificationWords {
            denied: t.denied,
            unknown: t.unknown,
            open_settings: t.open_settings,
        });
        let id = self.id;
        let (permission, sent) = (self.permission, self.sent);
        let said = match permission {
            NotifyPermission::Allowed => t.allowed,
            NotifyPermission::Denied => own.denied,
            NotifyPermission::Unknown => own.unknown,
        };
        let note = match (permission, self.on_open_settings) {
            (NotifyPermission::Allowed, _) | (_, None) => Said::from(said),
            (_, Some(open)) => Said::Line(vec![
                Bit::Words(format!("{said} ").into()),
                Bit::Inline(
                    LinkButton::new((id.clone(), "settings"), own.open_settings)
                        .on_click(move |_, window, cx| open(window, cx))
                        .into_any_element(),
                ),
            ]),
        };
        let on_test = self.on_test;
        let press = id.clone();
        SettingRow::new(id, t.title, move |_, _, _| {
            let state = match permission {
                NotifyPermission::Allowed => Some(("allowed", t.states.allowed)),
                NotifyPermission::Denied => Some(("denied", t.states.denied)),
                NotifyPermission::Unknown => None,
            };
            // Both words in one cell, the other unseen, so the button keeps its width once a test is sent.
            let label = |words: &'static str, unseen: bool| {
                el(&STYLES, "label")
                    .tag("span")
                    .when(unseen, |label| {
                        label.class(&STYLES, "unseen").attr("aria-hidden", "true")
                    })
                    .text(words)
            };
            let mut button = Button::new((press, "test"), if sent { t.again } else { t.test })
                .size(ButtonSize::Small)
                .content(
                    el(&STYLES, "labels")
                        .tag("span")
                        .child(label(t.test, sent))
                        .child(label(t.again, !sent)),
                );
            if let Some(on_test) = on_test {
                button = button.on_click(move |_, window, cx| on_test(window, cx));
            }
            el(&STYLES, "permission")
                .tag("span")
                .when_some(state, |permission, (state, words)| {
                    permission.child(
                        el(&STYLES, "state")
                            .tag("span")
                            .attr("data-state", state)
                            .text(words),
                    )
                })
                .element(button)
                .into_any_element()
        })
        .note(note)
    }
}

type Sound = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
type Play = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// The select's value for no sound.
const NONE: &str = "__none";

/// The sound a notification makes, chosen by name, with a way to hear the one chosen.
#[derive(IntoElement)]
pub struct NotificationSound {
    id: ElementId,
    /// The sounds there are, by name.
    sounds: Vec<SharedString>,
    /// The one chosen; `None` for none.
    value: Option<SharedString>,
    /// The system's own sound, as its value, for a system without named ones (Windows, Linux).
    system: Option<SharedString>,
    on_change: Option<Sound>,
    on_play: Option<Play>,
}

impl NotificationSound {
    pub fn new(
        id: impl Into<ElementId>,
        sounds: Vec<SharedString>,
        value: Option<SharedString>,
    ) -> NotificationSound {
        NotificationSound {
            id: id.into(),
            sounds,
            value,
            system: None,
            on_change: None,
            on_play: None,
        }
    }

    pub fn system(mut self, system: impl Into<SharedString>) -> NotificationSound {
        self.system = Some(system.into());
        self
    }

    pub fn on_change(
        mut self,
        on: impl Fn(Option<SharedString>, &mut Window, &mut App) + 'static,
    ) -> NotificationSound {
        self.on_change = Some(Rc::new(on));
        self
    }

    /// Plays a sound once. Choosing one plays it too, so the person hears what they chose.
    pub fn on_play(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> NotificationSound {
        self.on_play = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for NotificationSound {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.row().into_el(in_settings_page(), window, cx)
    }
}

impl SettingRows for NotificationSound {
    fn rows(self: Box<Self>, page: bool, window: &mut Window, cx: &mut App) -> Vec<El> {
        vec![self.row().into_el(page, window, cx)]
    }
}

impl NotificationSound {
    /// Its row.
    fn row(self) -> SettingRow {
        let t = &words().kit.setup.notification_sound;
        let id = self.id;
        let (sounds, value, system) = (self.sounds, self.value, self.system);
        let (on_change, on_play) = (self.on_change, self.on_play);
        let parts = id.clone();
        let mut row = SettingRow::new(id, t.title, move |_, _, _| {
            let named = |sound: &SharedString| -> SharedString {
                match system.as_ref() == Some(sound) {
                    true => t.system.into(),
                    false => sound.clone(),
                }
            };
            let option = |value: SharedString, label: SharedString| SelectOption {
                value,
                label,
                disabled: false,
            };
            let mut options = vec![option(NONE.into(), t.none.into())];
            if let Some(system) = &system {
                options.push(option(system.clone(), t.system.into()));
            }
            options.extend(
                sounds
                    .iter()
                    .map(|sound| option(sound.clone(), sound.clone())),
            );
            let play = on_play.clone();
            let mut select = Select::new(
                (parts.clone(), "sound"),
                options,
                Some(value.clone().unwrap_or(NONE.into())),
            )
            .label(t.title)
            .width(if system.is_none() { 132. } else { 168. });
            select = select.on_change(move |next, window, cx| {
                let sound = (next.as_ref() != NONE).then_some(next);
                if let Some(on_change) = &on_change {
                    on_change(sound.clone(), window, cx);
                }
                if let (Some(sound), Some(play)) = (&sound, &play) {
                    play(sound, window, cx);
                }
            });
            el(&STYLES, "sound")
                .tag("span")
                .when_some(on_play.zip(value), |sound, (play, value)| {
                    sound.element(
                        IconButton::new(
                            (parts.clone(), "play"),
                            IconName::Play,
                            t.play(&named(&value)),
                        )
                        .size(IconButtonSize::Small)
                        .on_click(move |_, window, cx| play(&value, window, cx)),
                    )
                })
                .element(Provide::new(Rc::new(GivesWidthUp(false)), select))
                .into_any_element()
        })
        .glyph(Icon::new(IconName::Sound).size(15.));
        if let Some(note) = t.note {
            row = row.note(note);
        }
        row
    }
}

/// Whether Althar sends what is used, with nothing of the person's in it.
#[derive(IntoElement)]
pub struct UsageData {
    id: ElementId,
    on: bool,
    /// DO_NOT_TRACK is set where Althar started: off, whatever was chosen, and not turned on here.
    do_not_track: bool,
    on_change: Option<Toggle>,
}

impl UsageData {
    pub fn new(id: impl Into<ElementId>, on: bool) -> UsageData {
        UsageData {
            id: id.into(),
            on,
            do_not_track: false,
            on_change: None,
        }
    }

    pub fn do_not_track(mut self, do_not_track: bool) -> UsageData {
        self.do_not_track = do_not_track;
        self
    }

    pub fn on_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> UsageData {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for UsageData {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.row().into_el(in_settings_page(), window, cx)
    }
}

impl SettingRows for UsageData {
    fn rows(self: Box<Self>, page: bool, window: &mut Window, cx: &mut App) -> Vec<El> {
        vec![self.row().into_el(page, window, cx)]
    }
}

impl UsageData {
    /// Its row.
    fn row(self) -> SettingSwitch {
        let t = &words().kit.setup.usage_data;
        SettingSwitch::build(
            self.id,
            t.title,
            self.on && !self.do_not_track,
            self.do_not_track,
            self.on_change,
        )
        .note(if self.do_not_track {
            t.do_not_track
        } else {
            t.note
        })
    }
}

/// Whether Althar sends a report when it crashes.
#[derive(IntoElement)]
pub struct CrashReports {
    id: ElementId,
    on: bool,
    /// DO_NOT_TRACK is set where Althar started: off, whatever was chosen, and not turned on here.
    do_not_track: bool,
    on_change: Option<Toggle>,
}

impl CrashReports {
    pub fn new(id: impl Into<ElementId>, on: bool) -> CrashReports {
        CrashReports {
            id: id.into(),
            on,
            do_not_track: false,
            on_change: None,
        }
    }

    pub fn do_not_track(mut self, do_not_track: bool) -> CrashReports {
        self.do_not_track = do_not_track;
        self
    }

    pub fn on_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> CrashReports {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for CrashReports {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.row().into_el(in_settings_page(), window, cx)
    }
}

impl SettingRows for CrashReports {
    fn rows(self: Box<Self>, page: bool, window: &mut Window, cx: &mut App) -> Vec<El> {
        vec![self.row().into_el(page, window, cx)]
    }
}

impl CrashReports {
    /// Its row.
    fn row(self) -> SettingSwitch {
        let t = &words().kit.setup.crash_reports;
        SettingSwitch::build(
            self.id,
            t.title,
            self.on && !self.do_not_track,
            self.do_not_track,
            self.on_change,
        )
        .note(if self.do_not_track {
            t.do_not_track
        } else {
            t.note
        })
    }
}

/// Crash reports as one line with its switch, where there is no list of settings round it: the first screen.
#[derive(IntoElement)]
pub struct CrashReportsLine {
    id: ElementId,
    on: bool,
    do_not_track: bool,
    on_change: Option<Toggle>,
}

impl CrashReportsLine {
    pub fn new(id: impl Into<ElementId>, on: bool) -> CrashReportsLine {
        CrashReportsLine {
            id: id.into(),
            on,
            do_not_track: false,
            on_change: None,
        }
    }

    pub fn do_not_track(mut self, do_not_track: bool) -> CrashReportsLine {
        self.do_not_track = do_not_track;
        self
    }

    pub fn on_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> CrashReportsLine {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for CrashReportsLine {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.crash_reports_line;
        let note = if self.do_not_track {
            t.do_not_track
        } else {
            t.note
        };
        let mut switch = Switch::new((self.id.clone(), "switch"), self.on && !self.do_not_track)
            .label(t.title)
            .described_by(note)
            .disabled(self.do_not_track);
        if let Some(on_change) = self.on_change {
            switch = switch.on_change(move |on, window, cx| on_change(on, window, cx));
        }
        el(&STYLES, "line")
            .tag("p")
            .id(self.id)
            .child(
                el(&STYLES, "lineWords")
                    .tag("span")
                    .child(el(&STYLES, "lineTitle").tag("span").text(t.title))
                    .text(" ")
                    .child(El::new().tag("span").text(note)),
            )
            .element(switch)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::{foundations::device::device, observe::Node};
    use althar_words::words;
    use gpui_kit::{IntoElement, Role, VisualTestContext};

    use super::{KeepAwake, NotificationSound};
    use crate::{
        harness::{app, click, nodes, open},
        setting_parts::InSettingsPage,
    };

    fn named(cx: &mut VisualTestContext, role: Role, name: &str) -> Node {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("no {role:?} named {name}"))
    }

    // "plays nothing when none is chosen" (`PreferencesEdges.test.tsx`).
    #[test]
    fn a_notifications_sound_plays_nothing_when_none_is_chosen() {
        let chosen = Rc::new(RefCell::new(Vec::new()));
        let played = Rc::new(RefCell::new(0));
        let mut app = app();
        app.update(gpui_kit::base::init);
        let (heard, plays) = (chosen.clone(), played.clone());
        let cx = open(&mut app, move |_, _| {
            let (heard, plays) = (heard.clone(), plays.clone());
            NotificationSound::new(
                "sound",
                vec!["Glass".into(), "Ping".into()],
                Some("Glass".into()),
            )
            .on_change(move |sound, _, _| heard.borrow_mut().push(sound))
            .on_play(move |_, _, _| *plays.borrow_mut() += 1)
            .into_any_element()
        });
        let field = named(cx, Role::ComboBox, "Sound").bounds.center();
        click(field, cx);
        let none = named(cx, Role::ListBoxOption, "None").bounds.center();
        click(none, cx);
        assert_eq!(*chosen.borrow(), [None]);
        assert_eq!(*played.borrow(), 0);
    }

    // "says so in the note’s place while it is on, on a settings page and off one, and only the note while it is off".
    #[test]
    fn keeping_awake_where_the_system_wont_says_so_in_the_notes_place_while_it_is_on() {
        let t = words().kit.setup.keep_awake(device().this);
        let (title, refused, note) = (
            t.title.to_string(),
            t.refused.to_string(),
            t.note.to_string(),
        );
        let awake = |on: bool| KeepAwake::new("awake", on, false).refused(true);
        let described = |cx: &mut VisualTestContext| {
            named(cx, Role::Switch, &title)
                .node
                .description()
                .map(str::to_owned)
        };
        let mut app = app();
        let cx = open(&mut app, move |_, _| awake(true).into_any_element());
        assert_eq!(described(cx), Some(refused.clone()));
        let mut app = crate::harness::app();
        let cx = open(&mut app, move |_, _| {
            InSettingsPage::provide(awake(true)).into_any_element()
        });
        assert_eq!(described(cx), Some(refused.clone()));
        let mut app = crate::harness::app();
        let cx = open(&mut app, move |_, _| {
            InSettingsPage::provide(awake(false)).into_any_element()
        });
        assert_eq!(described(cx), Some(note.clone()));
        assert_eq!(note, "The display can still sleep.");
    }
}
