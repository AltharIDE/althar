//! `setup/AboutAlthar`: the head of About Althar, on a white panel of its own: Althar's mark, its name and version
//! under a small Early access label, and at the end an update ready where there is one and Check for updates where
//! there isn't; along its foot, the ways out. And Help improve Althar: usage data and crash reports.
//!
//! Stood in for: Discord's mark (Simple Icons) isn't a brand of the kit's, so its place is an empty 13px box.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    dom::safe_href,
    forced::{self, Kind},
    foundations::{Icon, IconName, Logo},
    observe::Observe as _,
    primitives::{Button, ButtonSize, ButtonVariant, HeadingLevel, Pressable, Switch},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window,
    div, prelude::FluentBuilder as _,
};

use crate::preferences::{SettingGroup, SettingList, SettingRow};

static STYLES: Module = Module::new("setup/AboutAlthar/AboutAlthar.module.css");

type Do = Rc<dyn Fn(&mut Window, &mut App)>;

/// The head of About Althar.
#[derive(IntoElement)]
pub struct AboutHeader {
    id: ElementId,
    version: Option<SharedString>,
    update: Option<AnyElement>,
    website: Option<SharedString>,
    notes: Option<SharedString>,
    community: Option<SharedString>,
    on_notes: Option<Do>,
    on_report: Option<Do>,
    on_check: Option<Do>,
    checking: bool,
}

impl AboutHeader {
    pub fn new(id: impl Into<ElementId>) -> AboutHeader {
        AboutHeader {
            id: id.into(),
            version: None,
            update: None,
            website: None,
            notes: None,
            community: None,
            on_notes: None,
            on_report: None,
            on_check: None,
            checking: false,
        }
    }

    /// As words: 0.1.0; the name alone until it is known.
    pub fn version(mut self, version: impl Into<SharedString>) -> AboutHeader {
        self.version = Some(version.into());
        self
    }

    /// Under the name: an update ready to install, where there is one.
    pub fn update(mut self, update: impl IntoElement) -> AboutHeader {
        self.update = Some(update.into_any_element());
        self
    }

    /// Where each opens, in the browser; one left out isn't shown.
    pub fn website(mut self, url: impl Into<SharedString>) -> AboutHeader {
        self.website = Some(url.into());
        self
    }

    pub fn notes(mut self, url: impl Into<SharedString>) -> AboutHeader {
        self.notes = Some(url.into());
        self
    }

    pub fn community(mut self, url: impl Into<SharedString>) -> AboutHeader {
        self.community = Some(url.into());
        self
    }

    /// What's new, in the window: where given, it opens there rather than the notes in the browser.
    pub fn on_notes(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AboutHeader {
        self.on_notes = Some(Rc::new(on));
        self
    }

    /// Report a problem; without it, the app can't report.
    pub fn on_report(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AboutHeader {
        self.on_report = Some(Rc::new(on));
        self
    }

    /// Checks for a newer version now, while no update is ready; without it, the app doesn't update.
    pub fn on_check(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AboutHeader {
        self.on_check = Some(Rc::new(on));
        self
    }

    /// The check asked for is under way.
    pub fn checking(mut self, checking: bool) -> AboutHeader {
        self.checking = checking;
        self
    }
}

impl RenderOnce for AboutHeader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.about_header;
        let id = self.id;
        let name = match &self.version {
            Some(version) => t.name(version),
            None => "Althar".to_owned(),
        };
        let update: Option<AnyElement> = match self.update {
            Some(update) => Some(update),
            None => self.on_check.map(|check| {
                Button::new(
                    (id.clone(), "check"),
                    if self.checking { t.checking } else { t.check },
                )
                .size(ButtonSize::Small)
                .icon(IconName::Reload)
                .busy(self.checking)
                .disabled(self.checking)
                .on_click(move |_, window, cx| check(window, cx))
                .into_any_element()
            }),
        };
        let head = el(&STYLES, "head")
            .child(
                el(&STYLES, "logo")
                    .tag("span")
                    .element(Logo::new().size(30.)),
            )
            .child(
                el(&STYLES, "words")
                    .tag("span")
                    .child(el(&STYLES, "stage").tag("span").text(t.stage))
                    .child(el(&STYLES, "name").tag("strong").text(name)),
            )
            .child(
                el(&STYLES, "update")
                    .tag("span")
                    .when_some(update, |span, update| span.element(update)),
            );
        let website = out(
            (id.clone(), "website"),
            self.website,
            t.website,
            false,
            window,
            cx,
        );
        let notes = match self.on_notes {
            Some(on_notes) => Some(
                Button::new((id.clone(), "notes"), t.notes)
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small)
                    .on_click(move |_, window, cx| on_notes(window, cx))
                    .into_any_element(),
            ),
            None => out(
                (id.clone(), "notes"),
                self.notes,
                t.notes,
                false,
                window,
                cx,
            )
            .map(IntoElement::into_any_element),
        };
        let community = out(
            (id.clone(), "community"),
            self.community,
            t.community,
            true,
            window,
            cx,
        );
        let report = self.on_report.map(|report| {
            Button::new((id.clone(), "report"), t.report)
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .class(&STYLES, "report")
                .on_click(move |_, window, cx| report(window, cx))
        });
        el(&STYLES, "header")
            .tag("header")
            .on(div().id(id.clone()).role(Role::Banner))
            .observed()
            .child(head)
            .child(
                el(&STYLES, "ways")
                    .when_some(website, |ways, link| ways.child(link))
                    .when_some(notes, |ways, notes| ways.element(notes))
                    .when_some(community, |ways, link| ways.child(link))
                    .when_some(report, |ways, report| ways.element(report)),
            )
    }
}

/// A way out to the browser, looking as a small button does; nothing where its address isn't safe to open.
fn out(
    id: (ElementId, &'static str),
    href: Option<SharedString>,
    label: &'static str,
    discord: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<El> {
    let href = safe_href(href.as_deref())?;
    let (root, pointer) = Pressable {
        on_click: Some(Rc::new({
            let href = href.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.open_url(&href)
        })),
        ..Pressable::new(
            id.clone().into(),
            label.into(),
            forced::take(Kind::new("a")),
        )
    }
    .build(window, cx);
    Some(
        el(&STYLES, "out")
            .tag("a")
            .attr("href", href)
            .attr("target", "_blank")
            .attr("rel", "noreferrer")
            .id(id)
            .pointer(pointer)
            .on(root)
            .finish(|link| link.role(Role::Link).observe().into_any_element())
            .when(discord, |link| {
                link.child(
                    el(&STYLES, "mark")
                        .tag("svg")
                        .style("width", "13px")
                        .style("height", "13px"),
                )
            })
            .text(label)
            .element(Icon::new(IconName::External).size(11.)),
    )
}

type Toggle = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Whether Althar sends anonymous usage data and crash reports: a row and a switch each, and under their panel the one
/// line on what both send, which each switch is described by.
#[derive(IntoElement)]
pub struct HelpImprove {
    id: ElementId,
    usage: bool,
    crashes: bool,
    do_not_track: bool,
    heading_level: HeadingLevel,
    on_usage: Option<Toggle>,
    on_crashes: Option<Toggle>,
}

impl HelpImprove {
    pub fn new(id: impl Into<ElementId>, usage: bool, crashes: bool) -> HelpImprove {
        HelpImprove {
            id: id.into(),
            usage,
            crashes,
            do_not_track: false,
            heading_level: HeadingLevel::H2,
            on_usage: None,
            on_crashes: None,
        }
    }

    /// DO_NOT_TRACK is set where Althar started: both off, whatever was chosen, and not turned on here.
    pub fn do_not_track(mut self, do_not_track: bool) -> HelpImprove {
        self.do_not_track = do_not_track;
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> HelpImprove {
        self.heading_level = level;
        self
    }

    pub fn on_usage(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> HelpImprove {
        self.on_usage = Some(Rc::new(on));
        self
    }

    pub fn on_crashes(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> HelpImprove {
        self.on_crashes = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for HelpImprove {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.help_improve;
        let note = if self.do_not_track {
            t.do_not_track
        } else {
            t.note
        };
        let dnt = self.do_not_track;
        // Each switch is described by the line under the panel, which a row without a line of its own can't say.
        let one = |key: &'static str, title: &'static str, on: bool, change: Option<Toggle>| {
            let switch_id: ElementId = (ElementId::from((self.id.clone(), key)), "switch").into();
            SettingRow::new((self.id.clone(), key), title, move |ids, _, _| {
                let mut switch = Switch::new(switch_id, on && !dnt)
                    .label(ids.labelled_by)
                    .described_by(note)
                    .disabled(dnt);
                if let Some(change) = change {
                    switch = switch.on_change(move |on, window, cx| change(on, window, cx));
                }
                switch.into_any_element()
            })
        };
        SettingGroup::new(self.id.clone(), t.title)
            .heading_level(self.heading_level)
            .child(
                SettingList::new()
                    .rows(one("usage", t.usage, self.usage, self.on_usage.clone()))
                    .rows(one(
                        "crashes",
                        t.crashes,
                        self.crashes,
                        self.on_crashes.clone(),
                    )),
            )
            .child(
                el(&STYLES, "foot")
                    .tag("p")
                    .id((self.id.clone(), "note"))
                    .text(note),
            )
    }
}
