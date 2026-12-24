//! `thread/SmallChange`: a small change's card, where its thread opens (docs/decisions/reviews.md, "A small change is
//! reviewed after it merges"): its route as four stops, Change, Checks, Merge and Review, each with its time or where
//! it stands. The review is a stop like the others: drawn dashed while it waits for the merge, moved before Merge
//! where it was made a full task, and left off where no review follows. Pressing it changes which, until it merges.
//! What a small change is waits behind its name; what its review found, in the thread, behind See findings. Under its
//! title, who is on it (the lead, its effort, the reviewer) with Change the team…, from the moment the card appears: a
//! small change starts at once, and its team still changes.
//!
//! Where GPUI differs: the card says its merge to [`MergeFeel`] as it draws it, Merge where it is and Merge's knot as
//! where it goes, but isn't held as tall as it was nor given its thump (`MergeFeel::card` makes the card itself,
//! which the module's `.card` dresses here). A time is said as the web's default locale says it where the captures
//! are made, the hour and the minute on a twelve-hour clock.

use std::rc::Rc;

use althar_kit::{
    clock,
    css::{El, Module, el},
    dom::Rhythm,
    foundations::{Icon, IconName},
    primitives::{
        Align, AskCard, Button, ButtonSize, ButtonVariant, HoverCard, LinkButton, Menu,
        MenuRadioGroup, MenuRadioItem, MergeButton, MergeFeel, MergeFeelStage, MergeStanding,
        MergeTarget, OpenWith, Opening, Placement,
    },
};
use althar_words::{dates, types::SmallChangeText, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/SmallChange/SmallChange.module.css");

/// When its review reads it: after the merge, before it (a full task), or not at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SmallChangeReviewWhen {
    #[default]
    After,
    Before,
    None,
}

impl SmallChangeReviewWhen {
    /// Its name on the wire: `after`, `before`, `none`.
    pub fn as_str(self) -> &'static str {
        match self {
            SmallChangeReviewWhen::After => "after",
            SmallChangeReviewWhen::Before => "before",
            SmallChangeReviewWhen::None => "none",
        }
    }

    fn read(name: &str) -> Option<SmallChangeReviewWhen> {
        [
            SmallChangeReviewWhen::After,
            SmallChangeReviewWhen::Before,
            SmallChangeReviewWhen::None,
        ]
        .into_iter()
        .find(|when| when.as_str() == name)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChecksState {
    #[default]
    Waiting,
    Running,
    Passed,
    Failed,
    /// Its repository runs none.
    None,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SmallChangeChecks {
    pub state: ChecksState,
    pub passed: f64,
    pub total: f64,
    /// The first that failed, by name.
    pub failing: Option<SharedString>,
    pub at: Option<SharedString>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MergeState {
    #[default]
    Waiting,
    Ready,
    Merging,
    Queued,
    Merged,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SmallChangeMerge {
    pub state: MergeState,
    pub at: Option<SharedString>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReviewState {
    #[default]
    Waiting,
    Running,
    Clear,
    /// It found only what its project's rule keeps in the thread.
    Quiet,
    /// What it found waits on the person.
    Found,
    Fixing,
    Left,
    Stopped,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SmallChangeReview {
    pub when: SmallChangeReviewWhen,
    pub state: ReviewState,
    pub findings: f64,
    pub at: Option<SharedString>,
}

/// What it changed, once its lead reported: "6 files", "1 line in RunMenu.tsx".
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SmallChangeChanged {
    pub at: Option<SharedString>,
    pub words: Option<SharedString>,
}

/// The card's words a consumer says in place of the kit's (`text`): those that are words alone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SmallChangeWords {
    pub kicker: Option<SharedString>,
    pub full_task: Option<SharedString>,
    pub change: Option<SharedString>,
    pub checks: Option<SharedString>,
    pub merge: Option<SharedString>,
    pub review: Option<SharedString>,
    pub checks_passed: Option<SharedString>,
    pub checks_none: Option<SharedString>,
    pub ready: Option<SharedString>,
    pub merging: Option<SharedString>,
    pub queued: Option<SharedString>,
    pub after_merge: Option<SharedString>,
    pub before_merge: Option<SharedString>,
    pub reviewing: Option<SharedString>,
    pub clear: Option<SharedString>,
    pub quiet: Option<SharedString>,
    pub fixing: Option<SharedString>,
    pub stopped: Option<SharedString>,
    pub add_review: Option<SharedString>,
    pub change_team: Option<SharedString>,
    pub see_findings: Option<SharedString>,
    pub choices: Option<SharedString>,
    pub before: Option<SharedString>,
    pub before_note: Option<SharedString>,
    pub after: Option<SharedString>,
    pub none: Option<SharedString>,
}

/// What a story's JSON gives a small change's card.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SmallChangeProps {
    /// The task's title, which opens it.
    pub title: SharedString,
    pub started: SharedString,
    pub changed: SmallChangeChanged,
    pub checks: SmallChangeChecks,
    pub merge: SmallChangeMerge,
    pub review: SmallChangeReview,
    /// What a small change is, behind its name.
    pub explain: Option<SharedString>,
    /// Who is on it, in a line: "Sonnet 5.5 · Low, GPT-6.1 Sol reviews".
    pub team: Option<SharedString>,
    pub busy: bool,
    pub text: SmallChangeWords,
}

/// The kit's word, or the consumer's in its place.
macro_rules! said {
    ($text:expr, $over:expr, $word:ident) => {
        $over
            .$word
            .clone()
            .unwrap_or_else(|| SharedString::from($text.$word))
    };
}

/// A time as a thread says it: the clock's hour and minute, nothing where there is no time. One that names its zone
/// is read in the kit's ([`clock::zone`]); one that doesn't is the wall's, as `new Date` reads it.
fn when(iso: Option<&str>) -> String {
    let Some(iso) = iso else {
        return String::new();
    };
    let time = match iso.parse::<jiff::Timestamp>() {
        Ok(at) => at.to_zoned_datetime(clock::zone()).time(),
        Err(_) => match iso.parse::<jiff::civil::DateTime>() {
            Ok(at) => at.time(),
            Err(_) => return String::new(),
        },
    };
    dates::time(time)
}

/// The parts that say something, with a dot between.
fn joined(parts: &[Option<&str>]) -> String {
    parts
        .iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Where a stop stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    Done,
    Now,
    Todo,
    Failed,
    Found,
}

impl At {
    /// As `data-at` spells it.
    fn name(self) -> &'static str {
        match self {
            At::Done => "done",
            At::Now => "now",
            At::Todo => "todo",
            At::Failed => "failed",
            At::Found => "found",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Change,
    Checks,
    Merge,
    Review,
}

impl Key {
    fn name(self) -> &'static str {
        match self {
            Key::Change => "change",
            Key::Checks => "checks",
            Key::Merge => "merge",
            Key::Review => "review",
        }
    }
}

/// A stop of the route: where it stands, and the line under its name.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Stop {
    key: Key,
    sub: String,
    at: At,
    /// Waits for the merge: drawn dashed, with the track to it.
    later: bool,
}

fn stop(key: Key, sub: impl Into<String>, at: At) -> Stop {
    Stop {
        key,
        sub: sub.into(),
        at,
        later: false,
    }
}

/// The route's stops, in their order: the review after Merge, before it where it was made a full task, or left off.
fn route(props: &SmallChangeProps, t: &SmallChangeText) -> Vec<Stop> {
    let over = &props.text;
    let (changed, checks, merge, review) =
        (&props.changed, &props.checks, &props.merge, &props.review);
    let full = review.when == SmallChangeReviewWhen::Before;
    let change = match &changed.at {
        None => stop(Key::Change, t.started(&when(Some(&props.started))), At::Now),
        Some(at) => stop(
            Key::Change,
            joined(&[changed.words.as_deref(), Some(&when(Some(at)))]),
            At::Done,
        ),
    };
    let checked = match checks.state {
        ChecksState::Waiting => stop(
            Key::Checks,
            "",
            match changed.at {
                None => At::Todo,
                Some(_) => At::Now,
            },
        ),
        ChecksState::Running => stop(
            Key::Checks,
            t.checks_running(checks.passed, checks.total),
            At::Now,
        ),
        ChecksState::Failed => stop(
            Key::Checks,
            t.checks_failed(checks.failing.as_deref()),
            At::Failed,
        ),
        ChecksState::None => stop(Key::Checks, said!(t, over, checks_none), At::Done),
        ChecksState::Passed => stop(
            Key::Checks,
            joined(&[
                Some(&said!(t, over, checks_passed)),
                Some(&when(checks.at.as_deref())),
            ]),
            At::Done,
        ),
    };
    let merged = match merge.state {
        MergeState::Merged => stop(Key::Merge, when(merge.at.as_deref()), At::Done),
        MergeState::Ready => stop(Key::Merge, said!(t, over, ready), At::Now),
        MergeState::Merging => stop(Key::Merge, said!(t, over, merging), At::Now),
        MergeState::Queued => stop(Key::Merge, said!(t, over, queued), At::Now),
        MergeState::Waiting => stop(Key::Merge, "", At::Todo),
    };
    let reviewed = match review.state {
        ReviewState::Running => stop(Key::Review, said!(t, over, reviewing), At::Now),
        ReviewState::Clear => stop(Key::Review, said!(t, over, clear), At::Done),
        ReviewState::Quiet => stop(Key::Review, said!(t, over, quiet), At::Done),
        ReviewState::Found => stop(Key::Review, t.found(review.findings), At::Found),
        ReviewState::Fixing => stop(Key::Review, said!(t, over, fixing), At::Now),
        ReviewState::Left => stop(Key::Review, t.left(review.findings), At::Done),
        ReviewState::Stopped => stop(Key::Review, said!(t, over, stopped), At::Todo),
        ReviewState::Waiting if full => stop(Key::Review, said!(t, over, before_merge), At::Todo),
        ReviewState::Waiting => Stop {
            later: true,
            ..stop(Key::Review, said!(t, over, after_merge), At::Todo)
        },
    };
    match review.when {
        SmallChangeReviewWhen::None => vec![change, checked, merged],
        SmallChangeReviewWhen::Before => vec![change, checked, reviewed, merged],
        SmallChangeReviewWhen::After => vec![change, checked, merged, reviewed],
    }
}

/// Until it merges, its review can still move or go: before the merge, that is, where checks don't hold it either.
fn choosing(can: bool, review: SmallChangeReviewWhen, merge: MergeState) -> bool {
    can && review != SmallChangeReviewWhen::Before
        && matches!(merge, MergeState::Waiting | MergeState::Ready)
}

/// Where the card's merge stands, as its feel reads it.
fn stage(merge: MergeState) -> Option<MergeFeelStage> {
    match merge {
        MergeState::Waiting => None,
        MergeState::Ready => Some(MergeFeelStage::Ready),
        MergeState::Merging => Some(MergeFeelStage::Merging),
        MergeState::Queued => Some(MergeFeelStage::Queued),
        MergeState::Merged => Some(MergeFeelStage::Merged),
    }
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Review = Rc<dyn Fn(SmallChangeReviewWhen, &mut Window, &mut App)>;

/// A small change's route: its stops in a row, with Merge, and its review one of them.
#[derive(IntoElement)]
pub struct SmallChange {
    id: ElementId,
    props: SmallChangeProps,
    explain: Option<(AnyElement, SharedString)>,
    on_team: Option<Then>,
    on_open: Option<Then>,
    on_merge: Option<Then>,
    on_bypass_queue: Option<Then>,
    on_review: Option<Review>,
    on_findings: Option<Then>,
    on_open_review: Option<Then>,
    text: SmallChangeText,
}

impl SmallChange {
    pub fn new(id: impl Into<ElementId>, props: SmallChangeProps) -> SmallChange {
        SmallChange {
            id: id.into(),
            props,
            explain: None,
            on_team: None,
            on_open: None,
            on_merge: None,
            on_bypass_queue: None,
            on_review: None,
            on_findings: None,
            on_open_review: None,
            text: words().kit.thread.small_change,
        }
    }

    /// What a small change is, behind its name, where it is more than words: what shows, and its words, which
    /// describe the name.
    pub fn explain(
        mut self,
        explain: impl IntoElement,
        words: impl Into<SharedString>,
    ) -> SmallChange {
        self.explain = Some((explain.into_any_element(), words.into()));
        self
    }

    /// Opens the team dialog: its lead from its next turn, its reviewer until its review starts. Without it, no way
    /// in.
    pub fn on_team(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SmallChange {
        self.on_team = Some(Rc::new(on));
        self
    }

    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SmallChange {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Merge asks first, as every merge does; offered once it is ready.
    pub fn on_merge(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SmallChange {
        self.on_merge = Some(Rc::new(on));
        self
    }

    pub fn on_bypass_queue(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SmallChange {
        self.on_bypass_queue = Some(Rc::new(on));
        self
    }

    /// Changes when its review reads it, until it merges: before it makes it a full task. Without it, the stop is no
    /// button.
    pub fn on_review(
        mut self,
        on: impl Fn(SmallChangeReviewWhen, &mut Window, &mut App) + 'static,
    ) -> SmallChange {
        self.on_review = Some(Rc::new(on));
        self
    }

    /// Takes the person to what its review found, in the thread.
    pub fn on_findings(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SmallChange {
        self.on_findings = Some(Rc::new(on));
        self
    }

    /// Opens the review a full task was given, its own task.
    pub fn on_open_review(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SmallChange {
        self.on_open_review = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for SmallChange {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let SmallChange {
            id,
            props,
            explain,
            on_team,
            on_open,
            on_merge,
            on_bypass_queue,
            on_review,
            on_findings,
            on_open_review,
            text: t,
        } = self;
        let over = &props.text;
        let child = |what: &str| {
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.to_owned().into())
        };
        let (merge, review) = (props.merge.state, &props.review);
        let full = review.when == SmallChangeReviewWhen::Before;
        let choosing = choosing(on_review.is_some(), review.when, merge);
        let stops = route(&props, &t);
        let adding = choosing && review.when == SmallChangeReviewWhen::None;
        let columns = format!(
            "repeat({}, minmax(0, 1fr))",
            stops.len() + usize::from(adding)
        );
        let under =
            |key: Key| (stops.iter().position(|stop| stop.key == key).unwrap_or(0) + 1).to_string();
        let feel = MergeFeel::new(child("feel"), stage(merge));

        // The review's choices, behind what opens them: its name, or Review again where it was taken off.
        let menu = |name: &str, label: SharedString, plus: bool| {
            let link = child(name);
            let trigger = OpenWith(Box::new(move |opening: Opening| {
                let mut link = LinkButton::new(link, label)
                    .class(&STYLES, "choose")
                    .track_focus(&opening.focus);
                if let Some(popup) = opening.popup {
                    link = link.has_popup(popup);
                }
                if let Some(expanded) = opening.expanded {
                    link = link.expanded(expanded);
                }
                if plus {
                    link = link.leading(Icon::new(IconName::Plus).size(10.));
                }
                (link.into_any_element(), true)
            }));
            let choices = said!(t, over, choices);
            let on_review = on_review.clone();
            Menu::new(child(&format!("{name}-menu")), trigger, choices.clone())
                .width(240.)
                .align(Align::End)
                .child(
                    MenuRadioGroup::new(choices, review.when.as_str())
                        .on_change(move |value, window, cx| {
                            if let (Some(on), Some(when)) =
                                (&on_review, SmallChangeReviewWhen::read(&value))
                            {
                                on(when, window, cx);
                            }
                        })
                        .child(
                            MenuRadioItem::new("before", said!(t, over, before))
                                .description(said!(t, over, before_note)),
                        )
                        .child(MenuRadioItem::new("after", said!(t, over, after)))
                        .child(MenuRadioItem::new("none", said!(t, over, none))),
                )
        };

        let name = |key: Key| -> El {
            let what = el(&STYLES, "what").tag("span");
            match key {
                Key::Change => what.text(said!(t, over, change)),
                Key::Checks => what.text(said!(t, over, checks)),
                Key::Merge => what.text(said!(t, over, merge)),
                Key::Review if choosing => {
                    what.inline(menu("review", said!(t, over, review), false))
                }
                Key::Review => match on_open_review.clone().filter(|_| full) {
                    Some(on) => what.inline(
                        LinkButton::new(child("review"), said!(t, over, review))
                            .class(&STYLES, "choose")
                            .on_click(move |_, window, cx| on(window, cx)),
                    ),
                    None => what.text(said!(t, over, review)),
                },
            }
        };

        let mut list = el(&STYLES, "route")
            .tag("ol")
            .style("grid-template-columns", columns.clone())
            .id(child("route"))
            .on(div().id(child("stops")).role(Role::List))
            .observed();
        for stop in &stops {
            let mut knot = el(&STYLES, "knot").tag("span").attr("aria-hidden", "true");
            knot = match stop.at {
                At::Done => knot.child(
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Check).size(9.)),
                ),
                At::Failed => knot.child(
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Close).size(9.)),
                ),
                At::Found if review.findings < 10. => knot.text(review.findings.to_string()),
                _ => knot,
            };
            let mut item = el(&STYLES, "stop")
                .tag("li")
                .attr("data-at", stop.at.name())
                .when(stop.later, |item| item.attr("data-later", "true"))
                .on(div()
                    .id(child(&format!("stop-{}", stop.key.name())))
                    .role(Role::ListItem))
                .observed();
            item = match stop.key {
                // Merge's knot is where a merge goes once pressed, and fills as it lands: the feel measures it
                // where the module places every knot, at the stop's corner, and the knot stands in that box.
                Key::Merge => item.element(
                    div().absolute().top_0().left_0().child(
                        feel.target(
                            MergeTarget::Knot,
                            knot.id(child("merge-knot"))
                                .attr("data-merge-target", "knot")
                                .style("position", "relative"),
                            window,
                            cx,
                        ),
                    ),
                ),
                _ => item.child(knot),
            };
            item = item.child(name(stop.key));
            if !stop.sub.is_empty() {
                item = item.child(
                    el(&STYLES, "sub")
                        .tag("span")
                        .attr("title", stop.sub.clone())
                        .text(stop.sub.clone()),
                );
            }
            list = list.child(item);
        }
        if adding {
            list = list.child(
                el(&STYLES, "add")
                    .tag("li")
                    .on(div().id(child("add")).role(Role::ListItem))
                    .observed()
                    .inline(menu("add", said!(t, over, add_review), true)),
            );
        }

        // What waits on the person sits under its stop: Merge under Merge, See findings under Review. Pressed, Merge
        // gives its place at once to where the merge stands: never Merge again while its host has it.
        let merges = (merge == MergeState::Ready && on_merge.is_some())
            || merge == MergeState::Merging
            || (merge == MergeState::Queued && on_bypass_queue.is_some());
        let foot = |held: El| {
            el(&STYLES, "foot")
                .style("grid-template-columns", columns.clone())
                .child(held)
        };
        let foot = if merges {
            let mut button = MergeButton::new(child("merge"))
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Signal)
                .busy(props.busy)
                .words(said!(t, over, merge))
                .standing(match merge {
                    MergeState::Merging => Some(MergeStanding::Merging),
                    MergeState::Queued => Some(MergeStanding::Queued),
                    _ => None,
                });
            if let Some(on) = on_merge.clone() {
                button = button.on_merge(move |window, cx| on(window, cx));
            }
            if let Some(on) = on_bypass_queue.clone() {
                button = button.on_bypass_queue(move |window, cx| on(window, cx));
            }
            Some(foot(
                el(&STYLES, "act")
                    .style("grid-column", under(Key::Merge))
                    .element(feel.merge(button, None, window, cx)),
            ))
        } else {
            on_findings
                .clone()
                .filter(|_| review.state == ReviewState::Found)
                .map(|on| {
                    foot(
                        // `.to` on a box of its stop's column, and on the button it holds for its ink alone, its
                        // margins off: Taffy lays a button placed there itself, with its margin pulling it left,
                        // narrower than its words and its arrow.
                        el(&STYLES, "to")
                            .style("grid-column", under(Key::Review))
                            .element(
                                Button::new(child("findings"), said!(t, over, see_findings))
                                    .size(ButtonSize::Small)
                                    .variant(ButtonVariant::Quiet)
                                    .trailing_icon(IconName::Arrow)
                                    .class(&STYLES, "to")
                                    .m_0()
                                    .on_click(move |_, window, cx| on(window, cx)),
                            ),
                    )
                })
        };

        let kicker = match full {
            true => said!(t, over, full_task),
            false => said!(t, over, kicker),
        };
        let explain = explain.or_else(|| {
            let words = props.explain.clone()?;
            Some((
                el(&STYLES, "explain")
                    .text(words.clone())
                    .into_any_element(),
                words,
            ))
        });
        let kicker = match explain {
            None => kicker.into_any_element(),
            Some((card, words)) => {
                let named = child("named");
                let trigger = OpenWith(Box::new(move |opening: Opening| {
                    let focus = opening.focus.tab_stop(true);
                    (
                        el(&STYLES, "named")
                            .tag("span")
                            .id(named.clone())
                            .on(div().id(named).track_focus(&focus))
                            .text(kicker)
                            .into_any_element(),
                        true,
                    )
                }));
                HoverCard::new(child("explain"), trigger, card, words)
                    .width(280.)
                    .placement(Placement::Below)
                    .into_any_element()
            }
        };

        let title = el(&STYLES, "title").tag("p");
        let title = match on_open.clone() {
            Some(on) => title.inline(
                LinkButton::new(child("title"), props.title.clone())
                    .class(&STYLES, "titleLink")
                    .on_click(move |_, window, cx| on(window, cx)),
            ),
            None => title.text(props.title.clone()),
        };
        let team = (props.team.is_some() || on_team.is_some()).then(|| {
            el(&STYLES, "team")
                .tag("p")
                .when_some(props.team.clone(), |team, who| {
                    team.child(el(&STYLES, "who").tag("span").text(who))
                })
                .when_some(on_team.clone(), |team, on| {
                    team.element(
                        LinkButton::new(child("team"), said!(t, over, change_team))
                            .class(&STYLES, "choose")
                            .on_click(move |_, window, cx| on(window, cx)),
                    )
                })
        });

        let card = AskCard::new(id.clone(), IconName::After, kicker)
            .quiet(true)
            .child(title)
            .children(team)
            .child(list)
            .children(foot)
            .child(feel.clone());
        let card = el(&STYLES, "card")
            .attr("data-rhythm", Rhythm::Card.name())
            .holding()
            .styling(card);
        feel.felt("card", card, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(json: &str) -> SmallChangeProps {
        serde_json::from_str(json).unwrap()
    }

    fn text() -> SmallChangeText {
        words().kit.thread.small_change
    }

    const READY: &str = r#"{
        "title": "Usage card drops the time breakdown",
        "started": "2026-11-06T13:58:00",
        "changed": { "at": "2026-11-06T14:03:00", "words": "6 files" },
        "checks": { "state": "passed", "passed": 5, "total": 5, "failing": null, "at": "2026-11-06T14:12:00" },
        "merge": { "state": "ready", "at": null },
        "review": { "when": "after", "state": "waiting", "findings": 0, "at": null }
    }"#;

    fn keys(stops: &[Stop]) -> Vec<Key> {
        stops.iter().map(|stop| stop.key).collect()
    }

    #[test]
    fn says_a_time_by_the_clocks_hour_and_minute() {
        dates::write_in("en-US");
        assert_eq!(when(Some("2026-11-06T14:03:00")), "2:03 PM");
        assert_eq!(when(Some("2026-11-06T00:07:00")), "12:07 AM");
        assert_eq!(when(Some("2026-11-06T12:00:00")), "12:00 PM");
        assert_eq!(when(Some("soon")), "");
        assert_eq!(when(None), "");
    }

    #[test]
    fn joins_only_what_says_something() {
        assert_eq!(joined(&[Some("6 files"), Some("2:03")]), "6 files · 2:03");
        assert_eq!(joined(&[None, Some("2:03")]), "2:03");
        assert_eq!(joined(&[Some(""), None]), "");
    }

    #[test]
    fn a_ready_change_waits_at_merge_with_its_review_dashed_after_it() {
        dates::write_in("en-US");
        let stops = route(&props(READY), &text());
        assert_eq!(
            keys(&stops),
            [Key::Change, Key::Checks, Key::Merge, Key::Review]
        );
        assert_eq!(stops[0].sub, "6 files · 2:03 PM");
        assert_eq!(stops[0].at, At::Done);
        assert_eq!(stops[1].sub, "Passed · 2:12 PM");
        assert_eq!((stops[2].sub.as_str(), stops[2].at), ("Ready", At::Now));
        assert_eq!(
            (stops[3].sub.as_str(), stops[3].at, stops[3].later),
            ("After merge", At::Todo, true)
        );
    }

    #[test]
    fn just_started_its_lead_is_at_the_change_and_checks_are_to_come() {
        dates::write_in("en-US");
        let mut props = props(READY);
        props.changed = SmallChangeChanged::default();
        props.checks.state = ChecksState::Waiting;
        props.merge.state = MergeState::Waiting;
        let stops = route(&props, &text());
        assert_eq!(
            (stops[0].sub.as_str(), stops[0].at),
            ("Started 1:58 PM", At::Now)
        );
        assert_eq!((stops[1].sub.as_str(), stops[1].at), ("", At::Todo));
        assert_eq!((stops[2].sub.as_str(), stops[2].at), ("", At::Todo));
    }

    #[test]
    fn checks_say_how_many_passed_and_which_failed() {
        let mut props = props(READY);
        props.checks = SmallChangeChecks {
            state: ChecksState::Running,
            passed: 3.,
            total: 5.,
            ..SmallChangeChecks::default()
        };
        assert_eq!(route(&props, &text())[1].sub, "3 of 5");
        props.checks.state = ChecksState::Failed;
        props.checks.failing = Some("types".into());
        let failed = &route(&props, &text())[1];
        assert_eq!(
            (failed.sub.as_str(), failed.at),
            ("types failed", At::Failed)
        );
    }

    #[test]
    fn a_full_tasks_review_comes_before_merge_and_none_leaves_it_off() {
        let mut props = props(READY);
        props.review.when = SmallChangeReviewWhen::Before;
        let stops = route(&props, &text());
        assert_eq!(
            keys(&stops),
            [Key::Change, Key::Checks, Key::Review, Key::Merge]
        );
        assert_eq!(
            (stops[2].sub.as_str(), stops[2].later),
            ("Before merge", false)
        );
        props.review.when = SmallChangeReviewWhen::None;
        assert_eq!(
            keys(&route(&props, &text())),
            [Key::Change, Key::Checks, Key::Merge]
        );
    }

    #[test]
    fn what_a_review_found_waits_in_violet_and_left_as_is_is_done() {
        dates::write_in("en-US");
        let mut props = props(READY);
        props.merge = SmallChangeMerge {
            state: MergeState::Merged,
            at: Some("2026-11-06T14:15:00".into()),
        };
        props.review.state = ReviewState::Found;
        props.review.findings = 2.;
        let stops = route(&props, &text());
        assert_eq!((stops[2].sub.as_str(), stops[2].at), ("2:15 PM", At::Done));
        assert_eq!((stops[3].sub.as_str(), stops[3].at), ("2 found", At::Found));
        props.review.state = ReviewState::Left;
        let left = &route(&props, &text())[3];
        assert_eq!((left.sub.as_str(), left.at), ("2 left as is", At::Done));
    }

    #[test]
    fn a_consumers_words_stand_in_place_of_the_kits() {
        let mut props = props(READY);
        props.review = SmallChangeReview {
            when: SmallChangeReviewWhen::Before,
            state: ReviewState::Clear,
            ..SmallChangeReview::default()
        };
        props.text = serde_json::from_str(
            r#"{ "fullTask": "Small change", "clear": "Reviewed before Ship" }"#,
        )
        .unwrap();
        assert_eq!(route(&props, &text())[2].sub, "Reviewed before Ship");
        assert_eq!(props.text.full_task.as_deref(), Some("Small change"));
    }

    #[test]
    fn its_review_moves_only_until_it_merges_and_never_once_a_full_task() {
        use SmallChangeReviewWhen::*;
        assert!(choosing(true, After, MergeState::Ready));
        assert!(choosing(true, None, MergeState::Waiting));
        assert!(!choosing(true, After, MergeState::Merging));
        assert!(!choosing(true, After, MergeState::Merged));
        assert!(!choosing(true, Before, MergeState::Ready));
        assert!(!choosing(false, After, MergeState::Ready));
    }

    #[test]
    fn names_when_a_review_reads_as_the_wire_does() {
        for when in [
            SmallChangeReviewWhen::After,
            SmallChangeReviewWhen::Before,
            SmallChangeReviewWhen::None,
        ] {
            assert_eq!(SmallChangeReviewWhen::read(when.as_str()), Some(when));
        }
        assert_eq!(SmallChangeReviewWhen::read("later"), Option::None);
    }

    #[test]
    fn the_feel_reads_where_the_merge_stands() {
        assert_eq!(stage(MergeState::Waiting), None);
        assert_eq!(stage(MergeState::Queued), Some(MergeFeelStage::Queued));
        assert_eq!(stage(MergeState::Merged), Some(MergeFeelStage::Merged));
    }
}
