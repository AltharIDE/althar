//! `screens/Automations/Automations`: a project's Automations tab, a view of its own beside the board: work that starts
//! by itself, at a time or as something happens. A head with the way to make one and to pause them all, then the
//! automations as cards, one list down the middle of the project's ground, in the order they are given. The one that
//! paused itself comes first, violet, saying why in place of its prompt; one the person paused is quiet. Each card's chip
//! marks what starts it (a clock, a pull request, the branch, an issue); it says when it runs and where it stands, two
//! lines of its prompt, and its last seven runs as marks with what the last one did; the whole card opens the automation
//! as its own page. Making one is asking the coordinator, or New automation: no form opens in the list. With none yet, the
//! tab says what they are for and offers a few to start from, each opening a new one filled in, with New automation for a
//! blank one. While there are too few to fill a row, the same starters fill out the rest of it beside the cards, dashed
//! and quiet. Once all are paused, a band under the head says so with Resume all, and every card is quiet.
//!
//! GPUI places an absolute box in its parent, not in the nearest positioned ancestor, so a card's name, whose target is
//! stretched over the card on the web (`.cardName::after`), covers itself alone here: the card hears a press of the
//! pointer anywhere on it, and its name the keyboard's.

use std::rc::Rc;

use althar_kit::{
    css::{El, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{
        Align, Button, ClickHandler, Heading, HeadingLevel, IconButton, LinkButton, Menu, MenuItem,
        Pressable, Problem,
    },
};
use althar_words::{Part, words};
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use super::marks::{
    AutomationRunMark, AutomationTone, AutomationTrigger, STYLES, automation_chip, run_marks,
};

/// A row's worth: the cards a row holds at its widest, and so how many make one whole.
const ROW: usize = 3;

/// An automation as its card on the tab shows it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AutomationTile {
    pub id: SharedString,
    pub name: SharedString,
    /// When it runs, in words: Every weekday at 9:00.
    pub when: SharedString,
    /// What starts it, as its chip marks it: a time where unsaid.
    #[serde(default)]
    pub trigger: AutomationTrigger,
    /// Where it stands, in a few words, at its right: Next tomorrow 9:00, Running since 9:21, Paused itself.
    pub standing: SharedString,
    pub tone: AutomationTone,
    /// Paused, by the person or by itself: its chip shows the pause.
    pub paused: bool,
    pub prompt: SharedString,
    /// Why it paused itself, in a sentence: shown in place of its prompt.
    #[serde(default)]
    pub why: Option<SharedString>,
    /// Its latest runs, newest first: seven at most.
    pub runs: Vec<AutomationRunMark>,
}

/// One to start from, while there are none: what it is called, when it would run, and what it asks.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AutomationStarter {
    pub id: SharedString,
    pub name: SharedString,
    pub when: SharedString,
    #[serde(default)]
    pub trigger: AutomationTrigger,
    pub prompt: SharedString,
}

/// What a story's JSON gives the tab, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationsProps {
    /// In the order they show: the one that paused itself first.
    pub automations: Vec<AutomationTile>,
    /// A few to start from: while there are none, and beside the cards while they don't fill a row.
    pub starters: Vec<AutomationStarter>,
    /// Every automation is paused.
    pub all_paused: bool,
    /// Says where they run: on this computer, while Althar is open, as it isn't opened at login.
    pub r#where: bool,
    /// What went wrong with the last thing asked of them.
    pub error: Option<SharedString>,
}

type OnOpen = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type OnNew = Rc<dyn Fn(Option<&SharedString>, &mut Window, &mut App)>;
type OnPauseAll = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// A project's Automations tab.
#[derive(IntoElement)]
pub struct Automations {
    id: ElementId,
    props: AutomationsProps,
    heading_level: HeadingLevel,
    /// Where they run, in the consumer's words.
    where_text: Option<SharedString>,
    on_open: Option<OnOpen>,
    on_new: Option<OnNew>,
    on_pause_all: Option<OnPauseAll>,
    on_open_at_login: Option<Then>,
    style: StyleRefinement,
}

impl Automations {
    pub fn new(id: impl Into<ElementId>, props: AutomationsProps) -> Automations {
        Automations {
            id: id.into(),
            props,
            heading_level: HeadingLevel::H2,
            where_text: None,
            on_open: None,
            on_new: None,
            on_pause_all: None,
            on_open_at_login: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> Automations {
        self.heading_level = level;
        self
    }

    /// Where they run, in words of the consumer's own (`text={{ where }}`).
    pub fn where_text(mut self, words: impl Into<SharedString>) -> Automations {
        self.where_text = Some(words.into());
        self
    }

    /// Opens one as its own page.
    pub fn on_open(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Automations {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Opens a new one as its own page: blank, or filled in from a starter.
    pub fn on_new(
        mut self,
        on: impl Fn(Option<&SharedString>, &mut Window, &mut App) + 'static,
    ) -> Automations {
        self.on_new = Some(Rc::new(on));
        self
    }

    /// Pauses every automation, or resumes them. Runs under way finish.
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
}

impl Styled for Automations {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A `<button>` of the tab's own, by its class and its name.
fn button(
    class: &'static str,
    id: ElementId,
    name: SharedString,
    on_click: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let (root, pointer) = Pressable {
        on_click: Some(on_click),
        ..Pressable::new(id.clone(), name, forced::take(Kind::new("button")))
    }
    .build(window, cx);
    el(&STYLES, class)
        .tag("button")
        .attr("type", "button")
        .id(id)
        .pointer(pointer)
        .on(root)
        .observed()
}

/// New automation, blank.
fn new_button(id: ElementId, on_new: &OnNew) -> Button {
    let on = on_new.clone();
    Button::new(id, words().kit.screens.automations.new)
        .icon(IconName::Plus)
        .on_click(move |_, window, cx| on(None, window, cx))
}

/// One automation's card: the whole of it opens its page, through its name; its marks can be pointed at on their own.
fn tile(
    id: ElementId,
    one: &AutomationTile,
    on_open: Option<&OnOpen>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let t = &words().kit.screens.automations;
    let shell = match one.tone {
        AutomationTone::Yours => Some("cardYours"),
        AutomationTone::Paused => Some("cardPaused"),
        _ => None,
    };
    let toned = match one.tone {
        AutomationTone::Yours => Some("toneYours"),
        AutomationTone::Paused => Some("tonePaused"),
        AutomationTone::Live => Some("toneLive"),
        AutomationTone::Quiet => None,
    };
    let (by_pointer, by_keyboard) = (on_open.cloned(), on_open.cloned());
    let (pressed, keyed) = (one.id.clone(), one.id.clone());
    let name = button(
        "cardName",
        (id.clone(), "name").into(),
        one.name.clone(),
        // A press of the pointer goes on up to the card, which opens it; the keyboard's is the name's own.
        Rc::new(move |event: &ClickEvent, window, cx| {
            if let Some(on) = by_keyboard.as_ref().filter(|_| event.is_keyboard()) {
                on(&keyed, window, cx);
            }
        }),
        window,
        cx,
    )
    .text(one.name.clone());
    let last = match one.runs.first() {
        None => el(&STYLES, "cardLast").tag("span").text(t.never),
        Some(last) => el(&STYLES, "cardLast")
            .tag("span")
            .child(el(&STYLES, "cardAt").tag("span").text(last.at.clone()))
            .text(last.words.clone()),
    };
    el(&STYLES, "card")
        .tag("article")
        .when_some(shell, |card, shell| card.class(&STYLES, shell))
        .id(id.clone())
        .on(div()
            .id(id.clone())
            .role(Role::Article)
            .on_click(move |event, window, cx| {
                if let Some(on) = by_pointer.as_ref().filter(|_| !event.is_keyboard()) {
                    on(&pressed, window, cx);
                }
            }))
        .observed()
        .child(
            el(&STYLES, "cardTop")
                .tag("span")
                .child(automation_chip(
                    (id.clone(), "live"),
                    one.tone,
                    one.paused,
                    one.trigger,
                    28.,
                ))
                .child(
                    el(&STYLES, "cardTitle")
                        .tag("span")
                        .child(name)
                        .child(el(&STYLES, "cardWhen").tag("span").text(one.when.clone())),
                )
                .child(
                    el(&STYLES, "cardState")
                        .tag("span")
                        .when_some(toned, |state, toned| state.class(&STYLES, toned))
                        .text(one.standing.clone()),
                ),
        )
        .child(
            el(&STYLES, "cardPrompt")
                .tag("p")
                .when(one.why.is_some(), |prompt| prompt.class(&STYLES, "cardWhy"))
                .text(one.why.clone().unwrap_or_else(|| one.prompt.clone())),
        )
        .child(
            el(&STYLES, "cardFoot")
                .tag("span")
                .child(run_marks(&id, &one.runs))
                .child(last),
        )
}

/// Every automation is paused: a band under the head, with its mark, what it means, and Resume all.
fn paused_band(id: &ElementId, on_pause_all: Option<&OnPauseAll>) -> El {
    let t = &words().kit.screens.automations;
    let resume = on_pause_all.cloned().map(|on| {
        Button::new((id.clone(), "resume-all"), t.resume_all)
            .icon(IconName::Play)
            .on_click(move |_, window, cx| on(false, window, cx))
    });
    let band = el(&STYLES, "band")
        .on(div()
            .id((id.clone(), "band"))
            .role(Role::Status)
            .aria_label(t.all_paused))
        .finish(|band| band.observe().into_any_element())
        .child(
            el(&STYLES, "bandMark")
                .tag("span")
                .attr("aria-hidden", "true")
                .element(Icon::new(IconName::Hold).size(14.)),
        )
        .child(
            el(&STYLES, "bandWords")
                .child(el(&STYLES, "bandTitle").tag("span").text(t.all_paused))
                .child(el(&STYLES, "bandNote").tag("span").text(t.all_paused_note)),
        );
    match resume {
        Some(resume) => band.element(resume),
        None => band,
    }
}

/// What opens a new one from a starter.
fn from_starter(on_new: &OnNew, starter: &AutomationStarter) -> ClickHandler {
    let (on, id) = (on_new.clone(), starter.id.clone());
    Rc::new(move |_, window, cx| on(Some(&id), window, cx))
}

/// A starter's button as it is heard: its name, when it runs and what it asks.
fn starter_name(one: &AutomationStarter) -> SharedString {
    format!("{} {} {}", one.name, one.when, one.prompt).into()
}

/// While the person's own don't fill a row, the starters fill out the rest of it, dashed and quiet beside the cards, each
/// one press from a new one filled in. One already made from a starter, by its name, isn't offered again.
fn ideas(
    id: &ElementId,
    props: &AutomationsProps,
    on_new: &OnNew,
    window: &mut Window,
    cx: &mut App,
) -> Vec<El> {
    let room = ROW.saturating_sub(props.automations.len());
    let made = |one: &&AutomationStarter| props.automations.iter().any(|own| own.name == one.name);
    props
        .starters
        .iter()
        .filter(|one| !made(one))
        .take(room)
        .map(|one| {
            button(
                "idea",
                (id.clone(), SharedString::from(format!("idea-{}", one.id))).into(),
                starter_name(one),
                from_starter(on_new, one),
                window,
                cx,
            )
            .child(
                el(&STYLES, "ideaTop")
                    .tag("span")
                    .child(
                        el(&STYLES, "ideaPlus")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .element(Icon::new(IconName::Plus).size(12.)),
                    )
                    .child(el(&STYLES, "ideaName").tag("span").text(one.name.clone())),
            )
            .child(
                el(&STYLES, "ideaWhen")
                    .tag("span")
                    .element(Icon::new(one.trigger.mark()).size(11.))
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

/// None yet: what they are for, a few to start from, and New automation or what to say to the coordinator.
fn none_yet(
    id: &ElementId,
    starters: &[AutomationStarter],
    on_new: Option<&OnNew>,
    level: HeadingLevel,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let t = &words().kit.screens.automations;
    let mut none = el(&STYLES, "none")
        .tag("section")
        .on(div()
            .id((id.clone(), "none"))
            .role(Role::Region)
            .aria_label(t.empty_title))
        .observed()
        .child(
            el(&STYLES, "noneHead")
                .child(
                    el(&STYLES, "noneMark")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .element(Icon::new(IconName::Automation).size(18.)),
                )
                .child(
                    El::new().child(el(&STYLES, "noneTitle").styling(Heading::new(
                        (id.clone(), "none-title"),
                        level,
                        t.empty_title,
                    ))),
                ),
        );
    if let Some(on_new) = on_new.filter(|_| !starters.is_empty()) {
        let mut list = el(&STYLES, "starters")
            .tag("ul")
            .on(div().id((id.clone(), "starters")).role(Role::List))
            .observed();
        for one in starters {
            let own: ElementId = (
                id.clone(),
                SharedString::from(format!("starter-{}", one.id)),
            )
                .into();
            let starter = button(
                "starter",
                own.clone(),
                starter_name(one),
                from_starter(on_new, one),
                window,
                cx,
            )
            .child(
                el(&STYLES, "starterName")
                    .tag("span")
                    .text(one.name.clone()),
            )
            .child(
                el(&STYLES, "starterWhen")
                    .tag("span")
                    .element(Icon::new(one.trigger.mark()).size(12.))
                    .text(one.when.clone()),
            )
            .child(
                el(&STYLES, "starterPrompt")
                    .tag("span")
                    .text(one.prompt.clone()),
            );
            list = list.child(
                el(&STYLES, "starterItem")
                    .tag("li")
                    .on(div().id((own, "item")).role(Role::ListItem))
                    .observed()
                    .child(starter),
            );
        }
        none = none
            .child(el(&STYLES, "startersHead").styling(Heading::new(
                (id.clone(), "starters-title"),
                level.below(),
                t.starters,
            )))
            .child(list);
    }
    let ask = t
        .empty(t.example)
        .into_iter()
        .fold(el(&STYLES, "noneAsk").tag("p"), |ask, part| match part {
            Part::Words(words) => ask.text(words.into_owned()),
            Part::Item(example) => ask.child(el(&STYLES, "example").tag("span").text(example)),
        });
    let mut foot = el(&STYLES, "noneFoot");
    if let Some(on_new) = on_new {
        foot = foot.element(new_button((id.clone(), "new").into(), on_new));
    }
    none.child(foot.child(ask))
}

impl RenderOnce for Automations {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.screens.automations;
        let (id, props) = (self.id, self.props);
        let none = props.automations.is_empty();
        let all_paused = props.all_paused;
        let on_new = self.on_new.as_ref();
        let mut head = el(&STYLES, "head")
            .tag("header")
            .child(
                el(&STYLES, "headWords").child(el(&STYLES, "title").styling(Heading::new(
                    (id.clone(), "title"),
                    self.heading_level,
                    t.title,
                ))),
            );
        if let Some(on_new) = on_new.filter(|_| !none) {
            head = head.element(new_button((id.clone(), "new").into(), on_new));
        }
        if let Some(on) = self.on_pause_all.clone().filter(|_| !none || all_paused) {
            let (icon, label) = match all_paused {
                true => (IconName::Play, t.resume_all),
                false => (IconName::Hold, t.pause_all),
            };
            head = head.element(
                Menu::new(
                    (id.clone(), "more"),
                    IconButton::new((id.clone(), "more-button"), IconName::More, t.more),
                    t.more,
                )
                .align(Align::End)
                .width(230.)
                .child(
                    MenuItem::new(label)
                        .icon(icon)
                        .on_select(move |_, window, cx| on(!all_paused, window, cx)),
                ),
            );
        }
        let mut column = el(&STYLES, "column").child(head);
        if let Some(error) = &props.error {
            column = column.child(
                el(&STYLES, "error")
                    .element(Problem::new((id.clone(), "error"), error.to_string())),
            );
        }
        if all_paused {
            column = column.child(paused_band(&id, self.on_pause_all.as_ref()));
        }
        if props.r#where && !none {
            let said = self.where_text.unwrap_or(t.r#where.into());
            let mut line = el(&STYLES, "line").tag("p").text(said);
            if let Some(on) = self.on_open_at_login {
                line = line.text(" ").inline(
                    LinkButton::new((id.clone(), "at-login"), t.at_login)
                        .on_click(move |_, window, cx| on(window, cx)),
                );
            }
            column = column.child(line);
        }
        column = column.child(match none {
            true => none_yet(
                &id,
                &props.starters,
                on_new,
                self.heading_level.below(),
                window,
                cx,
            ),
            false => {
                let mut cards = el(&STYLES, "cards")
                    .when(all_paused, |cards| cards.class(&STYLES, "cardsPaused"));
                for one in &props.automations {
                    let own = (id.clone(), one.id.clone()).into();
                    cards = cards.child(tile(own, one, self.on_open.as_ref(), window, cx));
                }
                match on_new {
                    Some(on_new) => cards.children(ideas(&id, &props, on_new, window, cx)),
                    None => cards,
                }
            }
        });
        el(&STYLES, "view")
            .id(id.clone())
            .on(div().id(id))
            .refine(&self.style)
            .child(column)
    }
}
