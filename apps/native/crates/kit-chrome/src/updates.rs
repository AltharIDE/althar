//! `chrome/Updates`: every update in one place in the window's bar, left of CPU and MEM, in place of a line each: a
//! download glyph, a dot on it while something can update, turning while something does, the problem mark where
//! something didn't; nothing at all while everything is on its newest. It opens to a row each: Althar on this
//! computer, the workspace the window is on where that's another computer, and the workspace's workers, the most
//! urgent first. Each row can be put aside until its next release, with its × on hover; with none left, the glyph
//! goes, and says for a moment where they still are.
//!
//! The consumer says each row: where it stands, what it says, and what's at its end. It only draws.
//!
//! Drawn from `Updates.module.css`, compiled. Two things the web does that GPUI can't: the glyph's `title` (a native
//! tooltip; its `aria-label` is its name as on the web), and the `-webkit-line-clamp: 2` of a row's line, which is
//! the engine's to draw.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, HasPopup, Live},
    css::{El, Module, el},
    forced::Forced,
    foundations::{Icon, IconName, Logo},
    observe::Observe as _,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, CopyButton, Heading, HeadingLevel, IconButton,
        IconButtonSize, InitialFocus, LinkButton, OpenWith, Opening, Placement, Popover, Spinner,
        SpinnerSize, StepTrack, Tipped as _, track_of,
    },
};
use althar_words::{types::UpdatesText, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::sheet::Then;

static STYLES: Module = Module::new("chrome/Updates/Updates.module.css");

/// `width={380}`.
const WIDTH: f32 = 380.;

/// What a row is of: Althar on this computer, the window's workspace, the workspace's workers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateKind {
    App,
    Workspace,
    Workers,
}

impl UpdateKind {
    fn order(self) -> u8 {
        match self {
            UpdateKind::App => 0,
            UpdateKind::Workspace => 1,
            UpdateKind::Workers => 2,
        }
    }
}

/// Where a row stands: what can update, what waits or needs nothing (quiet), what runs, what's asked first, what
/// stopped, what's done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateTone {
    Offer,
    Quiet,
    Running,
    Asking,
    Failed,
    Done,
}

impl UpdateTone {
    fn urgency(self) -> u8 {
        match self {
            UpdateTone::Asking => 0,
            UpdateTone::Failed => 1,
            UpdateTone::Running => 2,
            UpdateTone::Offer => 3,
            UpdateTone::Quiet => 4,
            UpdateTone::Done => 5,
        }
    }

    /// `data-tone`.
    fn name(self) -> &'static str {
        match self {
            UpdateTone::Offer => "offer",
            UpdateTone::Quiet => "quiet",
            UpdateTone::Running => "running",
            UpdateTone::Asking => "asking",
            UpdateTone::Failed => "failed",
            UpdateTone::Done => "done",
        }
    }
}

/// A press the consumer hears: none from a story's JSON, which gives it no function.
#[derive(Clone, Default)]
pub struct Act(Option<Then>);

impl Act {
    pub fn new(on: impl Fn(&mut Window, &mut App) + 'static) -> Act {
        Act(Some(Rc::new(on)))
    }

    fn call(&self, window: &mut Window, cx: &mut App) {
        if let Some(on) = &self.0 {
            on(window, cx);
        }
    }
}

impl std::fmt::Debug for Act {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Act(..)" } else { "Act" })
    }
}

impl PartialEq for Act {
    fn eq(&self, other: &Act) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

/// What's at a row's end.
#[derive(Clone, Debug, PartialEq)]
pub enum UpdateEnd {
    Press {
        label: SharedString,
        on_press: Act,
    },
    /// Asked first, in the row: its Cancel, and the press that goes anyway, in the danger colour.
    Ask {
        label: SharedString,
        on_press: Act,
        on_cancel: Act,
    },
    Cancel {
        on_press: Act,
    },
    Steps {
        steps: Vec<SharedString>,
        at: usize,
    },
    Count {
        done: f64,
        of: f64,
    },
    Spinner,
    /// The command to run by hand, to copy: where the window can't run it.
    Copy {
        command: SharedString,
    },
}

impl UpdateEnd {
    /// Its press (`onPress`), where it has one.
    pub fn on_press(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> UpdateEnd {
        match &mut self {
            UpdateEnd::Press { on_press, .. }
            | UpdateEnd::Ask { on_press, .. }
            | UpdateEnd::Cancel { on_press } => *on_press = Act::new(on),
            _ => {}
        }
        self
    }

    /// An asked-first row's Cancel (`onCancel`).
    pub fn on_cancel(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> UpdateEnd {
        if let UpdateEnd::Ask { on_cancel, .. } = &mut self {
            *on_cancel = Act::new(on);
        }
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateRow {
    pub kind: UpdateKind,
    pub tone: UpdateTone,
    pub title: SharedString,
    pub line: Option<SharedString>,
    pub end: Option<UpdateEnd>,
    /// It can be put aside until its next release: what can update, waits or failed; not what runs, nor what's just
    /// done.
    pub hides: bool,
    /// Who it's of, in the glyph's name: Althar 0.10.1, runner-1, 3 workers.
    pub who: SharedString,
}

/// `orderUpdates`: the rows, most urgent first: asked first, what failed, what runs, what can update; Althar, then its
/// workspace, then its workers.
pub fn order_updates(rows: &[UpdateRow]) -> Vec<UpdateRow> {
    let mut ordered = rows.to_vec();
    ordered.sort_by_key(|row| (row.tone.urgency(), row.kind.order()));
    ordered
}

/// With none left: where they still are.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Still {
    #[serde(rename = "where")]
    pub place: SharedString,
}

/// What a story's JSON gives Updates, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdatesProps {
    /// The updates, each as it stands: none, and there's no glyph. A row holds its handlers, so a story's JSON gives
    /// them by hand.
    #[serde(skip)]
    pub rows: Vec<UpdateRow>,
    pub still: Option<Still>,
    pub checking: bool,
    pub open: Option<bool>,
}

type OnKind = Rc<dyn Fn(UpdateKind, &mut Window, &mut App)>;
type OnOpen = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// `Updates::new("updates", props).on_hide(…).on_check(…)`.
#[derive(IntoElement)]
pub struct Updates {
    id: ElementId,
    props: UpdatesProps,
    on_hide: Option<OnKind>,
    on_show: Option<Then>,
    on_check: Option<Then>,
    on_open_change: Option<OnOpen>,
}

impl Updates {
    pub fn new(id: impl Into<ElementId>, props: UpdatesProps) -> Updates {
        Updates {
            id: id.into(),
            props,
            on_hide: None,
            on_show: None,
            on_check: None,
            on_open_change: None,
        }
    }

    /// Puts one aside until its next release. Without it, no ×.
    pub fn on_hide(mut self, on: impl Fn(UpdateKind, &mut Window, &mut App) + 'static) -> Updates {
        self.on_hide = Some(Rc::new(on));
        self
    }

    /// With none left, the press on where they still are.
    pub fn on_show(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Updates {
        self.on_show = Some(Rc::new(on));
        self
    }

    /// Checks for a newer Althar now, as the app's menu does.
    pub fn on_check(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Updates {
        self.on_check = Some(Rc::new(on));
        self
    }

    pub fn on_open_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Updates {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

/// The glyph's name: what's under it, `ordered` as the glyph orders it.
pub fn glyph_label(ordered: &[UpdateRow]) -> String {
    let who: Vec<&str> = ordered.iter().map(|row| row.who.as_ref()).collect();
    words().kit.chrome.updates.label(&who)
}

fn text() -> &'static UpdatesText {
    &words().kit.chrome.updates
}

/// What's most urgent under the glyph, drawn on it.
fn glyph_icon(id: &ElementId, tone: UpdateTone) -> AnyElement {
    match tone {
        UpdateTone::Failed | UpdateTone::Asking => {
            Icon::new(IconName::Problem).size(13.).into_any_element()
        }
        UpdateTone::Running => Spinner::new((id.clone(), "spinner"))
            .size(SpinnerSize::Small)
            .into_any_element(),
        UpdateTone::Done => Icon::new(IconName::Check).size(13.).into_any_element(),
        _ => Icon::new(IconName::Download).size(13.).into_any_element(),
    }
}

/// The bar's glyph, which opens the popover.
#[derive(IntoElement)]
struct Glyph {
    id: ElementId,
    label: SharedString,
    tone: UpdateTone,
    opening: Opening,
}

impl RenderOnce for Glyph {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = althar_kit::primitives::Pressable {
            focus: Some(self.opening.focus.clone()),
            expanded: self.opening.expanded,
            description: Some(self.label.clone()),
            ..althar_kit::primitives::Pressable::new(
                self.id.clone(),
                self.label.clone(),
                Forced::default(),
            )
        }
        .build(window, cx);
        let marked = matches!(self.tone, UpdateTone::Offer | UpdateTone::Quiet);
        let popup = self.opening.popup.or(Some(HasPopup::Dialog));
        let expanded = self.opening.expanded == Some(true);
        el(&STYLES, "glyph")
            .tag("button")
            .when(marked, |glyph| glyph.class(&STYLES, "marked"))
            .attr("data-tone", self.tone.name())
            .attr("title", self.label.clone())
            .when(expanded, |glyph| glyph.attr("aria-expanded", "true"))
            .id(self.id.clone())
            .pointer(pointer)
            .on(root)
            .finish(move |glyph| {
                glyph
                    .aria(Aria {
                        has_popup: popup,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .element(glyph_icon(&self.id, self.tone))
    }
}

impl RenderOnce for Updates {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = text();
        let id = self.id.clone();
        let rows = std::mem::take(&mut self.props.rows);
        if rows.is_empty() {
            return match self.props.still {
                None => div().into_any_element(),
                Some(still) => {
                    // An output is a live status: read out as it appears.
                    let show = self.on_show;
                    el(&STYLES, "still")
                        .tag("output")
                        // Its own id, which keeps its `animation: still` (in, then gone) across frames.
                        .id((id.clone(), "still"))
                        .on(div().id((id.clone(), "still")).role(Role::Status))
                        .finish(|still| {
                            still
                                .aria(Aria {
                                    live: Some(Live::Polite),
                                    ..Aria::default()
                                })
                                .observe()
                                .into_any_element()
                        })
                        .element(
                            LinkButton::new((id, "show"), t.still(&still.place)).on_click(
                                move |_, window, cx| {
                                    if let Some(show) = &show {
                                        show(window, cx);
                                    }
                                },
                            ),
                        )
                        .into_any_element()
                }
            };
        }
        let ordered = order_updates(&rows);
        let tone = ordered.first().map_or(UpdateTone::Done, |row| row.tone);
        let label: SharedString = glyph_label(&ordered).into();

        let glyph = {
            let (glyph_id, label) = ((id.clone(), "glyph"), label.clone());
            OpenWith(Box::new(move |opening: Opening| {
                (
                    Glyph {
                        id: glyph_id.into(),
                        label,
                        tone,
                        opening,
                    }
                    .into_any_element(),
                    true,
                )
            }))
        };

        let head = el(&STYLES, "head")
            .child(el(&STYLES, "heading").tag("h2").styling(Heading::new(
                (id.clone(), "heading"),
                HeadingLevel::H2,
                t.heading,
            )))
            .when_some(self.on_check.clone(), |head, check| {
                let checking = self.props.checking;
                head.child(
                    el(&STYLES, "check").styling(
                        LinkButton::new(
                            (id.clone(), "check"),
                            if checking { t.checking } else { t.check },
                        )
                        .disabled(checking)
                        .on_click(move |_, window, cx| check(window, cx)),
                    ),
                )
            });

        let mut list = el(&STYLES, "rows")
            .tag("ul")
            .on(div().id((id.clone(), "rows")).role(Role::List))
            .observed();
        for row in &ordered {
            list = list.child(self.row(row, window, cx));
        }

        let peek = el(&STYLES, "peek").child(head).child(list);
        let mut popover = Popover::new((id.clone(), "popover"), glyph, t.heading)
            .placement(Placement::Below)
            .align(Align::End)
            .width(WIDTH)
            .initial_focus(InitialFocus::Panel)
            .child(peek);
        if let Some(open) = self.props.open {
            popover = popover.open(open);
        }
        if let Some(on) = self.on_open_change {
            popover = popover.on_open_change(move |open, window, cx| on(open, window, cx));
        }
        el(&STYLES, "updates")
            .tag("span")
            .element(popover)
            .into_any_element()
    }
}

impl Updates {
    /// A row of the popover: what it's of, what, the press or where it's got to, and its × on hover.
    fn row(&self, row: &UpdateRow, window: &mut Window, cx: &mut App) -> El {
        let id: ElementId = (
            self.id.clone(),
            SharedString::from(format!("row-{}", row.kind.order())),
        )
            .into();
        let row_id = |part: &'static str| -> ElementId { (id.clone(), part).into() };
        let t = text();
        let tile = match row.kind {
            UpdateKind::App => el(&STYLES, "tile")
                .tag("span")
                .attr("aria-hidden", "true")
                .element(Logo::new().size(15.)),
            UpdateKind::Workspace => el(&STYLES, "tile")
                .tag("span")
                .attr("aria-hidden", "true")
                .glyph(Icon::new(IconName::House).size(14.)),
            UpdateKind::Workers => el(&STYLES, "tile")
                .tag("span")
                .attr("aria-hidden", "true")
                .glyph(Icon::new(IconName::Worker).size(14.)),
        };
        let mut words_el = el(&STYLES, "words")
            .tag("span")
            .on(div().id(row_id("words")))
            .finish(|words| {
                words
                    .aria(Aria {
                        live: Some(Live::Polite),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .child(el(&STYLES, "title").tag("span").text(row.title.clone()));
        if let Some(line) = row.line.as_ref().filter(|line| !line.is_empty()) {
            words_el = words_el.child(
                el(&STYLES, "line")
                    .tag("span")
                    .attr("title", line.clone())
                    .text(line.clone()),
            );
        }
        let end = self.end(&id, row.end.as_ref(), el(&STYLES, "end").tag("span"));
        let hide = el(&STYLES, "hide").tag("span").when_some(
            self.on_hide.clone().filter(|_| row.hides),
            |hide, on_hide| {
                let kind = row.kind;
                hide.element(
                    IconButton::new(row_id("hide"), IconName::Close, t.hide)
                        .size(IconButtonSize::Small)
                        .tooltip(Some(Placement::Below))
                        .tipped((id.clone(), "hide-tip"), window, cx)
                        .on_click(move |_, window, cx| on_hide(kind, window, cx)),
                )
            },
        );
        el(&STYLES, "row")
            .tag("li")
            .attr("data-tone", row.tone.name())
            .on(div().id(id.clone()).role(Role::ListItem))
            .observed()
            .child(tile)
            .child(words_el)
            .child(end)
            .child(hide)
    }

    /// What's at a row's end, in its `.end`.
    fn end(&self, id: &ElementId, end: Option<&UpdateEnd>, at: El) -> El {
        let t = text();
        let part = |name: &'static str| -> ElementId { (id.clone(), name).into() };
        let Some(end) = end else { return at };
        match end {
            UpdateEnd::Press { label, on_press } => {
                let on = on_press.clone();
                at.element(
                    Button::new(part("press"), label.clone())
                        .size(ButtonSize::Small)
                        .on_click(move |_, window, cx| on.call(window, cx)),
                )
            }
            UpdateEnd::Ask {
                label,
                on_press,
                on_cancel,
            } => {
                let (press, cancel) = (on_press.clone(), on_cancel.clone());
                at.child(
                    el(&STYLES, "ask")
                        .tag("span")
                        .element(
                            LinkButton::new(part("cancel"), t.cancel)
                                .on_click(move |_, window, cx| cancel.call(window, cx)),
                        )
                        .element(
                            Button::new(part("press"), label.clone())
                                .size(ButtonSize::Small)
                                .variant(ButtonVariant::Danger)
                                .on_click(move |_, window, cx| press.call(window, cx)),
                        ),
                )
            }
            UpdateEnd::Cancel { on_press } => {
                let on = on_press.clone();
                at.element(
                    LinkButton::new(part("cancel"), t.cancel)
                        .on_click(move |_, window, cx| on.call(window, cx)),
                )
            }
            UpdateEnd::Steps { steps, at: step } => {
                let names: Vec<&str> = steps.iter().map(|step| step.as_ref()).collect();
                // `<StepTrack className={s.track}>`: the class on the track's own root.
                at.element(
                    StepTrack::new(part("track"), track_of(&names, *step, *step, false))
                        .class(&STYLES, "track"),
                )
            }
            UpdateEnd::Count { done, of } => {
                at.child(el(&STYLES, "count").tag("span").text(t.count(*done, *of)))
            }
            UpdateEnd::Spinner => {
                at.element(Spinner::new(part("spinner")).size(SpinnerSize::Small))
            }
            UpdateEnd::Copy { command } => {
                at.element(CopyButton::new(part("copy"), command.clone()).ghost(true))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement, Role};

    use super::*;
    use crate::offline::harness;

    fn row(kind: UpdateKind, tone: UpdateTone, title: &str, who: &str) -> UpdateRow {
        UpdateRow {
            kind,
            tone,
            title: title.to_string().into(),
            line: None,
            end: None,
            hides: true,
            who: who.to_string().into(),
        }
    }

    fn althar() -> UpdateRow {
        UpdateRow {
            end: Some(UpdateEnd::Press {
                label: "Restart".into(),
                on_press: Act::default(),
            }),
            ..row(
                UpdateKind::App,
                UpdateTone::Offer,
                "Althar 0.10.1 is ready",
                "Althar 0.10.1",
            )
        }
    }

    fn workers() -> UpdateRow {
        UpdateRow {
            end: Some(UpdateEnd::Press {
                label: "Update all".into(),
                on_press: Act::default(),
            }),
            ..row(
                UpdateKind::Workers,
                UpdateTone::Offer,
                "11 workers can update to 0.3.0",
                "11 workers",
            )
        }
    }

    fn open(rows: Vec<UpdateRow>) -> UpdatesProps {
        UpdatesProps {
            rows,
            open: Some(true),
            ..UpdatesProps::default()
        }
    }

    /// The most urgent first: asked first, what failed, what runs, what can update; then Althar, its workspace, its
    /// workers.
    #[test]
    fn orders_by_urgency_then_kind() {
        let rows = [
            row(UpdateKind::Workers, UpdateTone::Offer, "w", "w"),
            row(UpdateKind::App, UpdateTone::Done, "a", "a"),
            row(UpdateKind::Workspace, UpdateTone::Offer, "h", "h"),
            row(UpdateKind::Workers, UpdateTone::Failed, "f", "f"),
            row(UpdateKind::App, UpdateTone::Offer, "x", "x"),
        ];
        let order: Vec<&str> = order_updates(&rows)
            .iter()
            .map(|row| match row.title.as_ref() {
                "w" => "w",
                "a" => "a",
                "h" => "h",
                "f" => "f",
                _ => "x",
            })
            .collect();
        assert_eq!(order, ["f", "x", "h", "w", "a"]);
    }

    /// The glyph is named by who's under it, most urgent first.
    #[test]
    fn the_glyph_names_who_is_under_it() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            Updates::new(
                "updates",
                UpdatesProps {
                    rows: vec![workers(), althar()],
                    ..UpdatesProps::default()
                },
            )
            .into_any_element()
        });
        let glyph = harness::node(cx, Role::Button, "Updates: Althar 0.10.1 and 11 workers");
        assert_eq!(glyph.node.is_expanded(), Some(false));
    }

    /// `Open`: a row each, Althar's first, each with its press.
    #[test]
    fn open_lists_a_row_each() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            Updates::new("updates", open(vec![workers(), althar()])).into_any_element()
        });
        harness::after(althar_tokens::ENTER, cx);
        // Each row is a list item; Althar's press comes before the workers'.
        let nodes = harness::nodes(cx);
        let items = nodes
            .iter()
            .filter(|node| node.node.role() == Role::ListItem)
            .count();
        assert_eq!(items, 2);
        let restart = harness::node(cx, Role::Button, "Restart");
        let all = harness::node(cx, Role::Button, "Update all");
        assert!(harness::middle(&restart).y < harness::middle(&all).y);
    }

    /// `WaitsOnItsWorker`: never "Getting"; what it waits for, and Update anyway.
    #[test]
    fn a_waiting_worker_offers_update_anyway() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            let waiting = UpdateRow {
                tone: UpdateTone::Quiet,
                title: "hermes-box updates once it’s free".into(),
                line: Some("Something still runs on it.".into()),
                who: "hermes-box".into(),
                end: Some(UpdateEnd::Press {
                    label: "Update anyway".into(),
                    on_press: Act::default(),
                }),
                ..workers()
            };
            Updates::new("updates", open(vec![waiting])).into_any_element()
        });
        harness::after(althar_tokens::ENTER, cx);
        assert!(
            harness::texts(cx)
                .iter()
                .all(|line| !line.contains("Getting"))
        );
        harness::node(cx, Role::Button, "Update anyway");
    }

    /// With none left: no glyph, and where they still are, as a way there.
    #[test]
    fn with_none_left_it_says_where_they_still_are() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            Updates::new(
                "updates",
                UpdatesProps {
                    still: Some(Still {
                        place: "Settings › Computers".into(),
                    }),
                    ..UpdatesProps::default()
                },
            )
            .into_any_element()
        });
        harness::node(cx, Role::Button, "Still in Settings › Computers");
    }

    /// Without its handler no × is drawn; with one, each row that hides has it.
    #[test]
    fn the_hide_press_is_offered_where_given() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            Updates::new("updates", open(vec![workers()]))
                .on_hide(|_, _, _| {})
                .into_any_element()
        });
        harness::after(althar_tokens::ENTER, cx);
        harness::node(cx, Role::Button, "Hide until its next release");
    }
}
