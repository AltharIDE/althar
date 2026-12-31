//! `screens/Automations`: a project's Automations tab, a view of its own beside the board: work that starts by itself, at
//! a time or as something happens. A head with the way to make one and to pause them all, then the automations as cards,
//! in the order they are given. The one that paused itself comes first, violet, saying why in place of its prompt; one
//! the person paused is quiet. Each card's chip marks what starts it; it says when it runs and where it stands, two lines
//! of its prompt, and its last seven runs as marks with what the last one did; the whole card opens the automation as its
//! own page. With none yet, the tab says what they are for and offers a few to start from; while there are too few to fill
//! a row, the same starters fill out the rest of it. Once all are paused, a band under the head says so with Resume all.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{
        Align, Button, Heading, HeadingLevel, IconButton, LinkButton, Menu, MenuItem, Pressable,
        Problem,
    },
};
use althar_words::{Part, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};

use serde::Deserialize;

use super::marks::{AutomationRunMark, AutomationTone, AutomationTrigger, STYLES, chip, run_marks};

/// An automation as its card on the tab shows it.
#[derive(Clone, Debug, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationTile {
    pub id: SharedString,
    pub name: SharedString,
    /// When it runs, in words: Every weekday at 9:00.
    pub when: SharedString,
    pub trigger: AutomationTrigger,
    /// Where it stands, in a few words, at its right: Next tomorrow 9:00, Running since 9:21, Paused itself.
    pub standing: SharedString,
    pub tone: AutomationTone,
    /// Paused, by the person or by itself: its chip shows the pause.
    pub paused: bool,
    pub prompt: SharedString,
    /// Why it paused itself, in a sentence: shown in place of its prompt.
    pub why: Option<SharedString>,
    /// Its latest runs, newest first: seven at most.
    pub runs: Vec<AutomationRunMark>,
}

/// One to start from: what it is called, when it would run, and what it asks.
#[derive(Clone, Debug, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationStarter {
    pub id: SharedString,
    pub name: SharedString,
    pub when: SharedString,
    pub trigger: AutomationTrigger,
    pub prompt: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationsProps {
    /// In the order they show: the one that paused itself first.
    pub automations: Vec<AutomationTile>,
    /// A few to start from: while there are none, and beside the cards while they don't fill a row.
    pub starters: Vec<AutomationStarter>,
    /// Every automation is paused.
    pub all_paused: bool,
    /// Says where they run: on this computer, while Althar is open, as it isn't opened at login.
    pub location: Option<SharedString>,
    /// What went wrong with the last thing asked of them.
    pub error: Option<SharedString>,
}

type Opens = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type News = Rc<dyn Fn(Option<&SharedString>, &mut Window, &mut App)>;
type Pauses = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// A project's automations.
#[derive(IntoElement)]
pub struct Automations {
    id: ElementId,
    props: AutomationsProps,
    on_open: Opens,
    on_new: Option<News>,
    on_pause_all: Option<Pauses>,
    on_open_at_login: Option<Then>,
}

/// A row's worth: the cards a row holds at its widest, and so how many make one whole.
const ROW: usize = 3;

impl Automations {
    pub fn new(id: impl Into<ElementId>, props: AutomationsProps) -> Automations {
        Automations {
            id: id.into(),
            props,
            on_open: Rc::new(|_, _, _| {}),
            on_new: None,
            on_pause_all: None,
            on_open_at_login: None,
        }
    }

    /// Opens one as its own page.
    pub fn on_open(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Automations {
        self.on_open = Rc::new(on);
        self
    }

    /// Opens a new one as its own page: blank, or filled in from a starter. Without it, none is offered.
    pub fn on_new(
        mut self,
        on: impl Fn(Option<&SharedString>, &mut Window, &mut App) + 'static,
    ) -> Automations {
        self.on_new = Some(Rc::new(on));
        self
    }

    /// Pauses every automation, or resumes them. Runs under way finish. Without it, neither is offered.
    pub fn on_pause_all(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Automations {
        self.on_pause_all = Some(Rc::new(on));
        self
    }

    /// Has Althar opened at login, in the background.
    pub fn on_open_at_login(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Automations {
        self.on_open_at_login = Some(Rc::new(on));
        self
    }

    fn sub(&self, part: impl Into<SharedString>) -> ElementId {
        (self.id.clone(), part.into()).into()
    }

    /// One automation's card: the whole of it opens its page, through its name.
    fn tile(&self, one: &AutomationTile, window: &mut Window, cx: &mut App) -> El {
        let t = &words().kit.screens.automations;
        let id = self.sub(format!("card-{}", one.id));
        let (naming, pressing) = (self.on_open.clone(), self.on_open.clone());
        let (named, pressed) = (one.id.clone(), one.id.clone());
        let name: ElementId = (id.clone(), "name").into();
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(move |_, window, cx| {
                cx.stop_propagation();
                naming(&named, window, cx);
            })),
            ..Pressable::new(
                name.clone(),
                one.name.clone(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        let state = match one.tone {
            AutomationTone::Yours => "cardState toneYours",
            AutomationTone::Paused => "cardState tonePaused",
            AutomationTone::Live => "cardState toneLive",
            AutomationTone::Quiet => "cardState",
        };
        let card = match one.tone {
            AutomationTone::Yours => "card cardYours",
            AutomationTone::Paused => "card cardPaused",
            _ => "card",
        };
        let last = el(&STYLES, "cardLast").tag("span");
        let last = match one.runs.first() {
            None => last.text(t.never),
            Some(run) => last
                .child(el(&STYLES, "cardAt").tag("span").text(run.at.clone()))
                .text(run.words.clone()),
        };
        el(&STYLES, card)
            .tag("article")
            .on(div()
                .id(id.clone())
                .role(Role::Article)
                .on_click(move |_, window, cx| pressing(&pressed, window, cx)))
            .observed()
            .child(
                el(&STYLES, "cardTop")
                    .tag("span")
                    .child(chip(id.clone(), one.tone, one.paused, one.trigger, 28.))
                    .child(
                        el(&STYLES, "cardTitle")
                            .tag("span")
                            .child(
                                el(&STYLES, "cardName")
                                    .attr("dir", "auto")
                                    .tag("button")
                                    .attr("dir", "auto")
                                    .id(name)
                                    .pointer(pointer)
                                    .on(root)
                                    .finish(|name| name.observe().into_any_element())
                                    .text(one.name.clone()),
                            )
                            .child(
                                el(&STYLES, "cardWhen")
                                    .tag("span")
                                    .attr("title", one.when.clone())
                                    .text(one.when.clone()),
                            ),
                    )
                    .child(el(&STYLES, state).tag("span").text(one.standing.clone())),
            )
            .child(match &one.why {
                Some(why) => el(&STYLES, "cardPrompt cardWhy").tag("p").text(why.clone()),
                None => el(&STYLES, "cardPrompt").tag("p").text(one.prompt.clone()),
            })
            .child(
                el(&STYLES, "cardFoot")
                    .tag("span")
                    .child(run_marks(
                        &id,
                        &one.runs,
                        t.marks(one.runs.len().min(7) as f64),
                        |at, words| t.mark(at, words),
                        window,
                        cx,
                    ))
                    .child(last),
            )
    }

    /// Every automation is paused: a band under the head, with its mark, what it means, and Resume all.
    fn band(&self) -> El {
        let t = &words().kit.screens.automations;
        let on = self.on_pause_all.clone();
        el(&STYLES, "band")
            .on(div()
                .id(self.sub("band"))
                .role(Role::Status)
                .aria_label(t.all_paused))
            .finish(|host| {
                host.aria(Aria {
                    live: Some(Live::Polite),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .child(
                el(&STYLES, "bandMark")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .glyph(Icon::new(IconName::Hold).size(14.)),
            )
            .child(
                el(&STYLES, "bandWords")
                    .child(el(&STYLES, "bandTitle").tag("span").text(t.all_paused))
                    .child(el(&STYLES, "bandNote").tag("span").text(t.all_paused_note)),
            )
            .when_some(on, |band, on| {
                band.element(
                    Button::new(self.sub("resume"), t.resume_all)
                        .icon(IconName::Play)
                        .on_click(move |_, window, cx| on(false, window, cx)),
                )
            })
    }

    /// A starter's press, under the module's names for its parts.
    fn starter(
        &self,
        one: &AutomationStarter,
        class: &'static str,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let id = self.sub(format!("{class}-{}", one.id));
        let (on, starter) = (self.on_new.clone(), one.id.clone());
        let name = SharedString::from(format!("{} {} {}", one.name, one.when, one.prompt));
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(move |_, window, cx| {
                if let Some(on) = &on {
                    on(Some(&starter), window, cx);
                }
            })),
            ..Pressable::new(id.clone(), name, forced::take(Kind::new("button")))
        }
        .build(window, cx);
        el(&STYLES, class)
            .tag("button")
            .id(id)
            .pointer(pointer)
            .on(root)
            .finish(|starter| starter.observe().into_any_element())
    }

    /// While the person's own don't fill a row, the starters fill out the rest of it, dashed and quiet beside the cards.
    /// One already made from a starter, by its name, isn't offered again.
    fn ideas(&self, window: &mut Window, cx: &mut App) -> Vec<El> {
        if self.on_new.is_none() {
            return Vec::new();
        }
        let made = &self.props.automations;
        let room = ROW.saturating_sub(made.len());
        let offered: Vec<&AutomationStarter> = self
            .props
            .starters
            .iter()
            .filter(|one| !made.iter().any(|each| each.name == one.name))
            .take(room)
            .collect();
        offered
            .into_iter()
            .map(|one| {
                self.starter(one, "idea", window, cx)
                    .child(
                        el(&STYLES, "ideaTop")
                            .tag("span")
                            .child(
                                el(&STYLES, "ideaPlus")
                                    .tag("span")
                                    .attr("aria-hidden", "true")
                                    .glyph(Icon::new(IconName::Plus).size(12.)),
                            )
                            .child(el(&STYLES, "ideaName").tag("span").text(one.name.clone())),
                    )
                    .child(
                        el(&STYLES, "ideaWhen")
                            .tag("span")
                            .glyph(Icon::new(one.trigger.icon()).size(11.))
                            .text(one.when.clone()),
                    )
                    .child(
                        el(&STYLES, "ideaPrompt")
                            .tag("span")
                            .text(one.prompt.clone()),
                    )
            })
            .collect()
    }

    fn new_button(&self, part: &'static str) -> Button {
        let on = self.on_new.clone();
        Button::new(self.sub(part), words().kit.screens.automations.new)
            .icon(IconName::Plus)
            .on_click(move |_, window, cx| {
                if let Some(on) = &on {
                    on(None, window, cx);
                }
            })
    }

    /// None yet: what they are for, a few to start from, and New automation or what to say to the coordinator.
    fn none(&self, window: &mut Window, cx: &mut App) -> El {
        let t = &words().kit.screens.automations;
        let mut none = el(&STYLES, "none")
            .tag("section")
            .on(div()
                .id(self.sub("none"))
                .role(Role::Region)
                .aria_label(t.empty_title))
            .observed()
            .child(
                el(&STYLES, "noneHead")
                    .child(
                        el(&STYLES, "noneMark")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .glyph(Icon::new(IconName::Automation).size(18.)),
                    )
                    .child(
                        El::new().child(el(&STYLES, "noneTitle").styling(Heading::new(
                            self.sub("none-title"),
                            HeadingLevel::H3,
                            t.empty_title,
                        ))),
                    ),
            );
        if !self.props.starters.is_empty() && self.on_new.is_some() {
            let mut starters = el(&STYLES, "starters")
                .tag("ul")
                .on(div().id(self.sub("starters")).role(Role::List))
                .observed();
            for one in &self.props.starters {
                let starter = self
                    .starter(one, "starter", window, cx)
                    .child(
                        el(&STYLES, "starterName")
                            .tag("span")
                            .text(one.name.clone()),
                    )
                    .child(
                        el(&STYLES, "starterWhen")
                            .tag("span")
                            .glyph(Icon::new(one.trigger.icon()).size(12.))
                            .text(one.when.clone()),
                    )
                    .child(
                        el(&STYLES, "starterPrompt")
                            .tag("span")
                            .text(one.prompt.clone()),
                    );
                starters = starters.child(
                    el(&STYLES, "starterItem")
                        .tag("li")
                        .on(div()
                            .id(self.sub(format!("starter-item-{}", one.id)))
                            .role(Role::ListItem))
                        .observed()
                        .child(starter),
                );
            }
            none = none
                .child(el(&STYLES, "startersHead").styling(Heading::new(
                    self.sub("starters-title"),
                    HeadingLevel::H4,
                    t.starters,
                )))
                .child(starters);
        }
        let example = el(&STYLES, "example").tag("span").text(t.example);
        let ask =
            t.empty(example)
                .into_iter()
                .fold(el(&STYLES, "noneAsk").tag("p"), |ask, part| match part {
                    Part::Words(words) => ask.text(words.into_owned()),
                    Part::Item(example) => ask.child(example),
                });
        none.child(
            el(&STYLES, "noneFoot")
                .element(self.new_button("new-first"))
                .child(ask),
        )
    }
}

impl RenderOnce for Automations {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.screens.automations;
        let none = self.props.automations.is_empty();
        let all_paused = self.props.all_paused;
        let mut head = el(&STYLES, "head")
            .tag("header")
            .on(div().id(self.sub("head")).role(Role::Banner))
            .observed()
            .child(
                el(&STYLES, "headWords").child(el(&STYLES, "title").styling(Heading::new(
                    self.sub("title"),
                    HeadingLevel::H2,
                    t.title,
                ))),
            );
        if !none && self.on_new.is_some() {
            head = head.element(self.new_button("new"));
        }
        if let Some(on) = self.on_pause_all.clone().filter(|_| !none || all_paused) {
            head = head.element(
                Menu::new(
                    self.sub("more-menu"),
                    IconButton::new(self.sub("more"), IconName::More, t.more),
                    t.more,
                )
                .align(Align::End)
                .width(230.)
                .child(
                    MenuItem::new(if all_paused {
                        t.resume_all
                    } else {
                        t.pause_all
                    })
                    .icon(if all_paused {
                        IconName::Play
                    } else {
                        IconName::Hold
                    })
                    .on_select(move |_, window, cx| on(!all_paused, window, cx)),
                ),
            );
        }
        let mut column = el(&STYLES, "column").child(head);
        if let Some(error) = self.props.error.clone() {
            column =
                column.child(el(&STYLES, "error").element(Problem::new(self.sub("error"), error)));
        }
        if all_paused {
            column = column.child(self.band());
        }
        if let Some(location) = self.props.location.clone().filter(|_| !none) {
            let mut line = el(&STYLES, "line").tag("p").text(location);
            if let Some(on) = self.on_open_at_login.clone() {
                line = line.text(" ").inline(
                    LinkButton::new(self.sub("at-login"), t.at_login)
                        .on_click(move |_, window, cx| on(window, cx)),
                );
            }
            column = column.child(line);
        }
        column = if none {
            column.child(self.none(window, cx))
        } else {
            let mut cards = el(
                &STYLES,
                if all_paused {
                    "cards cardsPaused"
                } else {
                    "cards"
                },
            );
            for one in &self.props.automations {
                cards = cards.child(self.tile(one, window, cx));
            }
            column.child(cards.children(self.ideas(window, cx)))
        };
        el(&STYLES, "view")
            .on(div().id(self.id.clone()).overflow_y_scroll().slides())
            .child(column)
    }
}
