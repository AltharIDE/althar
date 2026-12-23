//! `screens/Home`: the window you come back to, once there are projects. Its middle is a place to ask, a little above
//! the middle as the eye has it, with Althar's light at its foot, always; the page scrolls over it. Under the composer,
//! what needs you, gathered under the project each is from, a line each, and what the loop did since you looked, as one
//! line that opens. Beside it, every project, and under them what the window puts there. A chat open takes the middle's
//! place, under its bar ([`ChatBar`]): the way back home, which Escape takes too once nothing in the chat has.
//!
//! - The web is given what is in progress and makes the projects' rows of it; here the consumer gives the list itself,
//!   made of what it already knows ([`Home::new`]).
//! - The first call to come to a home at rest arrives piece by piece, as on the web ([`arrives`]), and as the window
//!   opens onto it ([`Launch`](crate::Launch)) its middle does too.

mod chat_bar;

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Light, ProjectMark},
    motion::{
        arrive::{Arrives, arrives},
        list_motion::{Lists, Options, list_motion},
    },
    primitives::{
        Caret, Disclosure, DisclosureTrigger, Fold, HeadingLevel, OWN_ESCAPE, OpenWith, Opening,
        Pressable, VisuallyHidden, overlaid,
    },
    slot::Slotted,
};
use althar_kit_home::{NeedList, ProjectList, ProjectRef, SinceRow, SinceRowProps};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window,
    div, prelude::FluentBuilder as _,
};

pub use chat_bar::{ChatBar, ChatBarProject, HomeOpenChat};

static STYLES: Module = Module::new("screens/Home/Home.module.css");

/// A project's mark over its calls, in px.
const MARK: f32 = 18.;

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnEvent = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// Something that waits on you, as the home is given it: its line, by its key, and whose it is, to gather it under. A
/// call just answered here stays where it was, its line settled.
pub struct HomeNeed {
    pub key: SharedString,
    pub project: ProjectRef,
    pub line: AnyElement,
}

/// Something the loop did, as its line is given it, by the event's id.
pub struct HomeEvent {
    pub id: SharedString,
    pub line: SinceRowProps,
    /// It opens what it happened to.
    pub opens: bool,
}

/// The home: a place to ask, what needs you, and the projects.
#[derive(IntoElement)]
pub struct Home {
    id: ElementId,
    projects: ProjectList,
    ask: Vec<AnyElement>,
    chats: Vec<AnyElement>,
    open: Option<(AnyElement, HomeOpenChat)>,
    elsewhere: Option<AnyElement>,
    needs: Vec<HomeNeed>,
    since: Vec<HomeEvent>,
    looked: SharedString,
    on_back: Option<Then>,
    on_open_event: Option<OnEvent>,
}

impl Home {
    pub fn new(id: impl Into<ElementId>, projects: ProjectList) -> Home {
        Home {
            id: id.into(),
            projects,
            ask: Vec::new(),
            chats: Vec::new(),
            open: None,
            elsewhere: None,
            needs: Vec::new(),
            since: Vec::new(),
            looked: SharedString::default(),
            on_back: None,
            on_open_event: None,
        }
    }

    /// What stands in the middle of the page, each piece centred and as wide as the middle up to the composer's width:
    /// an idea of what to ask over the composer.
    pub fn ask(mut self, pieces: impl IntoIterator<Item = AnyElement>) -> Home {
        self.ask = pieces.into_iter().collect();
        self
    }

    /// Under the projects at the side: the person's chats.
    pub fn chats(mut self, chats: impl IntoIterator<Item = AnyElement>) -> Home {
        self.chats = chats.into_iter().collect();
        self
    }

    /// A chat open: it takes the middle's place, under its bar, which says it as `chat` does.
    pub fn open(mut self, open: impl IntoElement, chat: HomeOpenChat) -> Home {
        self.open = Some((open.into_any_element(), chat));
        self
    }

    /// Back from the open chat to the home: its way back, and Escape.
    pub fn on_back(mut self, back: impl Fn(&mut Window, &mut App) + 'static) -> Home {
        self.on_back = Some(Rc::new(back));
        self
    }

    /// At the top of the middle, over what it holds: what waits on the person in their other workspaces.
    pub fn elsewhere(mut self, elsewhere: impl IntoElement) -> Home {
        self.elsewhere = Some(elsewhere.into_any_element());
        self
    }

    /// What waits on you, in order.
    pub fn needs(mut self, needs: Vec<HomeNeed>) -> Home {
        self.needs = needs;
        self
    }

    /// What the loop did, and when you last looked: 3 h ago.
    pub fn since(mut self, since: Vec<HomeEvent>, looked: impl Into<SharedString>) -> Home {
        self.since = since;
        self.looked = looked.into();
        self
    }

    /// Opens what something the loop did happened to, by the event's id.
    pub fn on_open_event(
        mut self,
        open: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Home {
        self.on_open_event = Some(Rc::new(open));
        self
    }
}

/// The needs gathered by project, each project where its first one is.
fn groups_of(needs: Vec<HomeNeed>) -> Vec<(ProjectRef, Vec<HomeNeed>)> {
    let mut groups: Vec<(ProjectRef, Vec<HomeNeed>)> = Vec::new();
    for need in needs {
        match groups
            .iter_mut()
            .find(|(project, _)| project.seed == need.project.seed)
        {
            Some((_, lines)) => lines.push(need),
            None => groups.push((need.project.clone(), vec![need])),
        }
    }
    groups
}

/// A heading of the home's, in a class of its own, with what stands before its words.
fn heading(id: ElementId, level: usize, class: &'static str, words: SharedString) -> El {
    el(&STYLES, class)
        .tag(if level == 2 { "h2" } else { "h3" })
        .on(div()
            .id(id)
            .role(Role::Heading)
            .aria_level(level)
            .aria_label(words))
        .observed()
}

/// The line that says how much the loop did since you looked, which opens it.
#[derive(IntoElement)]
struct SinceLine {
    id: ElementId,
    words: SharedString,
    opening: Opening,
}

impl RenderOnce for SinceLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            slot: Slotted::from(&self.opening),
            ..Pressable::new(
                self.id,
                self.words.clone(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        el(&STYLES, "sinceLine")
            .tag("button")
            .attr("type", "button")
            .pointer(pointer)
            .on(root)
            .observed()
            .child(el(&STYLES, "sinceWords").tag("span").text(self.words))
            .element(Caret::new())
    }
}

/// One project's calls, under its mark and name; the lines needn't say whose again.
fn group(
    id: &ElementId,
    project: ProjectRef,
    lines: Vec<HomeNeed>,
    lists: &Lists,
    arrives: &Arrives,
) -> El {
    let at: ElementId = (id.clone(), project.seed.clone()).into();
    let head = heading(
        (at.clone(), "head").into(),
        3,
        "groupHead",
        project.name.clone(),
    )
    .element(ProjectMark::new(project.seed.clone(), project.ink).size(MARK))
    .text(project.name.clone());
    el(&STYLES, "group")
        .tag("section")
        .on(div()
            .id(at.clone())
            .role(Role::Region)
            .aria_label(project.name.clone()))
        .observed()
        .element({
            let key = SharedString::from(format!("group:{}", project.seed));
            let head = arrives.piece(key.clone(), div().child(head));
            lists.item(key, div().child(head))
        })
        .element(
            NeedList::new(
                (at, "calls"),
                lines
                    .into_iter()
                    .map(|need| {
                        let line = arrives.piece(need.key.clone(), div().child(need.line));
                        (lists.item(need.key, div().child(line))).into_any_element()
                    })
                    .collect::<Vec<_>>(),
            )
            .whose(false)
            .heading_level(HeadingLevel::H4),
        )
}

/// What the loop did since you looked: one line, which opens to a line each.
fn since_of(id: &ElementId, since: Vec<HomeEvent>, looked: &str, open: Option<OnEvent>) -> El {
    let words = SharedString::from(words().kit.screens.home.since(since.len() as f64, looked));
    let line_id: ElementId = (id.clone(), "since-line").into();
    let line = OpenWith(Box::new(move |opening| {
        let line = SinceLine {
            id: line_id,
            words,
            opening,
        };
        (line.into_any_element(), true)
    }));
    let events = el(&STYLES, "events")
        .tag("ul")
        .on(div().id((id.clone(), "events")).role(Role::List))
        .children(since.into_iter().map(|event| {
            let mut row = SinceRow::new((id.clone(), event.id.clone()), event.line);
            if let Some(open) = open.clone().filter(|_| event.opens) {
                let id = event.id.clone();
                row = row.on_open(move |window, cx| open(&id, window, cx));
            }
            El::new()
                .tag("li")
                .on(div()
                    .id((
                        id.clone(),
                        SharedString::from(format!("event-{}", event.id)),
                    ))
                    .role(Role::ListItem))
                .observed()
                .element(row)
        }));
    el(&STYLES, "since").styling(
        Disclosure::new((id.clone(), "since"))
            .child(DisclosureTrigger::new(line))
            .child(Fold::new().bleed(false).child(events)),
    )
}

impl RenderOnce for Home {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.screens.home;
        let id = self.id;
        let mut stream = el(&STYLES, "stream")
            .tag("main")
            .on(div().id((id.clone(), "main")).role(Role::Main))
            .observed()
            .child(
                El::new()
                    .tag("h1")
                    .on(div()
                        .id((id.clone(), "title"))
                        .role(Role::Heading)
                        .aria_level(1)
                        .aria_label(text.title))
                    .observed()
                    .class(&STYLES, "title")
                    .element(VisuallyHidden::new(text.title)),
            );
        match self.open {
            Some((open, chat)) => {
                let mut held = el(&STYLES, "open");
                let mut root = div().id((id.clone(), "open"));
                if let Some(back) = self.on_back {
                    let escapes = back.clone();
                    // Escape goes back too, once nothing in the chat has taken it.
                    root = root.on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let owned = || {
                            window
                                .context_stack()
                                .iter()
                                .any(|context| context.contains(OWN_ESCAPE))
                        };
                        if event.keystroke.key != "escape"
                            || window.default_prevented()
                            || overlaid(window, cx)
                            || owned()
                        {
                            return;
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                        escapes(window, cx);
                    });
                    held = held.element(ChatBar::new(
                        (id.clone(), "chat-bar"),
                        text.back,
                        text.back_key,
                        chat,
                        move |window, cx| back(window, cx),
                    ));
                }
                stream = stream.child(
                    held.on(root)
                        .child(el(&STYLES, "chat").child(El::new().element(open))),
                );
            }
            None => {
                let waits = !self.needs.is_empty();
                // Those it was drawn with are there.
                let waited = window.use_keyed_state((id.clone(), "waited"), cx, |_, _| waits);
                let came =
                    waited.update(cx, |waited, _| !std::mem::replace(waited, waits)) && waits;
                let arrives = arrives((id.clone(), "arrives"), came, window, cx);
                let groups = groups_of(self.needs);
                let keys = groups
                    .iter()
                    .flat_map(|(project, lines)| {
                        std::iter::once(SharedString::from(format!("group:{}", project.seed)))
                            .chain(lines.iter().map(|need| need.key.clone()))
                    })
                    .collect();
                let lists = list_motion(
                    (id.clone(), "motion"),
                    vec![("needs".into(), keys)],
                    Options::default(),
                    window,
                    cx,
                );
                let mut page = el(&STYLES, "page")
                    // As tall as what it is laid in, which `.middle`'s share of it is worked out of: GPUI's layout takes no
                    // height from a part's insets for what is inside it.
                    .style("height", "100%")
                    .on(div().id((id.clone(), "page")).overflow_y_scroll())
                    .children(
                        self.elsewhere
                            .map(|elsewhere| el(&STYLES, "elsewhere").element(elsewhere)),
                    )
                    // `min-height: calc(46% + 38px)`: the engine takes a share or px, so the px stand over it.
                    .child(El::new().style("height", "38px").style("flex-shrink", "0"))
                    .child(el(&STYLES, "middle").style("min-height", "46%").children(
                        self.ask.into_iter().enumerate().map(|(at, one)| {
                            let key = SharedString::from(format!("ask-{at}"));
                            El::new().element(match arrives.any() {
                                true => arrives.piece(key, div().child(one)),
                                false => one.into_any_element(),
                            })
                        }),
                    ));
                if waits {
                    let needs =
                        el(&STYLES, "needs")
                            .tag("section")
                            .on(div()
                                .id((id.clone(), "needs"))
                                .role(Role::Region)
                                .aria_label(text.needs))
                            .observed()
                            .element(
                                arrives.piece(
                                    "title",
                                    div().child(
                                        heading(
                                            (id.clone(), "needs-title").into(),
                                            2,
                                            "needsTitle",
                                            text.needs.into(),
                                        )
                                        .text(text.needs),
                                    ),
                                ),
                            )
                            .children(groups.into_iter().map(|(project, lines)| {
                                group(&id, project, lines, &lists, &arrives)
                            }));
                    let below = el(&STYLES, "below").element(lists.root(needs)).when(
                        !self.since.is_empty(),
                        |below| {
                            let since = since_of(&id, self.since, &self.looked, self.on_open_event);
                            below.element(arrives.piece("since", div().child(since)))
                        },
                    );
                    page = page.element(arrives.within(below));
                }
                stream = stream
                    .child(
                        el(&STYLES, "light").element(Light::new((id.clone(), "light")).height(0.7)),
                    )
                    .child(page);
            }
        }
        el(&STYLES, "home")
            .on(div().id(id.clone()))
            .child(stream)
            .child(
                el(&STYLES, "side")
                    .on(div().id((id, "side")).overflow_y_scroll())
                    .child(el(&STYLES, "projects").styling(self.projects))
                    .children(self.chats.into_iter().map(|one| El::new().element(one))),
            )
    }
}
