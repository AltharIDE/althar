//! `outputs/ShipButton`: Ship, naming its route: the button says every stop (review, push, ready, merge), the ones this
//! Ship skips faded, and its chevron sets them. Hovering it says what it will do in a sentence, with How Ship works a
//! click away: a dialog of the stops in plain words, where a click on a stop's icon turns it on or off for this Ship.
//! Under way, the same button greys and keeps its route, the stop it is at in bold.
//!
//! The split is made here rather than by `SplitButton`, which takes its main half's words as a string: Ship's is two
//! lines (its name over its route). The halves are the kit's `Button`s under the `.ship` element, so the module's
//! `.ship > button` rules reach them as they do on the web; the chevron's shape is `SplitButton`'s own (GPUI's style,
//! as that primitive has it). A stop's `title` (the dialog's why, on a fixed stop) has no counterpart in GPUI.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _},
    control::edge,
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{
        Icon, IconName,
        vocabulary::{ShipFar, ShipStop},
    },
    observe::Observe as _,
    primitives::{
        Align, Button, ButtonProps, ButtonSize, ButtonVariant, Dialog, HoverCard, LinkButton, Menu,
        MenuItem, MenuSegment, MenuSegments, MenuSeparator, MenuSwitchItem, OpenWith, Opener as _,
        Opening, Placement, Pressable,
    },
    theme::{colour, wash},
};
use althar_words::{
    args::{About, Route},
    words,
};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div, point, prelude::FluentBuilder as _, px,
};
use serde::{Deserialize, Serialize};

static STYLES: Module = Module::new("outputs/ShipButton/ShipButton.module.css");
static BUTTON: Module = Module::new("primitives/Button/Button.module.css");

/// The stops, in the order a Ship takes them.
pub const ORDER: [ShipStop; 4] = [
    ShipStop::Review,
    ShipStop::Push,
    ShipStop::Ready,
    ShipStop::Merge,
];

/// A Ship's route: whether its review comes first, and how far it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ShipRoute {
    pub review: bool,
    pub far: ShipFar,
}

impl Default for ShipRoute {
    fn default() -> ShipRoute {
        ShipRoute {
            review: true,
            far: ShipFar::Ready,
        }
    }
}

/// What the words name: the commits that go, where they go, who reviews them, and whether merging is someone else's.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShipAbout {
    /// "2 commits".
    pub commits: SharedString,
    /// "PR #820", or "a new pull request".
    pub to: SharedString,
    /// The reviewer's name, where it has one.
    pub reviewer: Option<SharedString>,
    /// Main needs someone else's approval: merging is theirs.
    pub theirs: bool,
}

/// What a Ship is doing under way, in its place, and the stop it is at.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct UnderWay {
    pub label: SharedString,
    pub at: ShipStop,
}

/// Whether a route takes a stop: Push always; Ready where it goes that far, or its pull request is ready already.
pub fn takes(route: &ShipRoute, stop: ShipStop, ready_already: bool) -> bool {
    match stop {
        ShipStop::Review => route.review,
        ShipStop::Push => true,
        ShipStop::Ready => ready_already || route.far != ShipFar::Push,
        ShipStop::Merge => route.far == ShipFar::Merge,
    }
}

/// A stop turned on or off, the route kept whole: Push always goes, and Merge needs Ready.
pub fn toggled(route: &ShipRoute, stop: ShipStop, on: bool) -> ShipRoute {
    match stop {
        ShipStop::Review => ShipRoute {
            review: on,
            ..*route
        },
        ShipStop::Push => *route,
        ShipStop::Ready => ShipRoute {
            far: if on { ShipFar::Ready } else { ShipFar::Push },
            ..*route
        },
        ShipStop::Merge => ShipRoute {
            far: if on { ShipFar::Merge } else { ShipFar::Ready },
            ..*route
        },
    }
}

pub fn same_route(one: &ShipRoute, other: &ShipRoute) -> bool {
    one == other
}

fn icon_of(stop: ShipStop) -> IconName {
    match stop {
        ShipStop::Review => IconName::Search,
        ShipStop::Push => IconName::Up,
        ShipStop::Ready => IconName::Pr,
        ShipStop::Merge => IconName::After,
    }
}

/// A stop by its name: Review.
fn stop_name(stop: ShipStop) -> &'static str {
    let t = &words().kit.outputs.ship_button.stop;
    match stop {
        ShipStop::Review => t.review,
        ShipStop::Push => t.push,
        ShipStop::Ready => t.ready,
        ShipStop::Merge => t.merge,
    }
}

/// A stop as the route line says it: review.
fn line_name(stop: ShipStop) -> &'static str {
    let t = &words().kit.outputs.ship_button.line;
    match stop {
        ShipStop::Review => t.review,
        ShipStop::Push => t.push,
        ShipStop::Ready => t.ready,
        ShipStop::Merge => t.merge,
    }
}

fn far_name(far: ShipFar) -> &'static str {
    let t = &words().kit.outputs.ship_button.far;
    match far {
        ShipFar::Push => t.push,
        ShipFar::Ready => t.ready,
        ShipFar::Merge => t.merge,
    }
}

pub fn about_of(about: &ShipAbout) -> About<'_> {
    About {
        commits: &about.commits,
        to: &about.to,
        reviewer: about.reviewer.as_deref(),
        theirs: about.theirs,
    }
}

pub fn route_of(route: &ShipRoute) -> Route<'_> {
    Route {
        review: route.review,
        far: route.far.as_str(),
    }
}

/// The route, small: every stop with arrows between, the ones it skips faded.
#[derive(IntoElement)]
pub struct ShipRouteLine {
    id: ElementId,
    route: ShipRoute,
    ready_already: bool,
    at: Option<ShipStop>,
}

impl ShipRouteLine {
    pub fn new(id: impl Into<ElementId>, route: ShipRoute) -> ShipRouteLine {
        ShipRouteLine {
            id: id.into(),
            route,
            ready_already: false,
            at: None,
        }
    }

    pub fn ready_already(mut self, ready_already: bool) -> ShipRouteLine {
        self.ready_already = ready_already;
        self
    }

    /// Under way: the stop it is at, in bold, the ones before it done and those after faded.
    pub fn at(mut self, at: Option<ShipStop>) -> ShipRouteLine {
        self.at = at;
        self
    }

    fn build(self) -> El {
        let t = &words().kit.outputs.ship_button;
        let at_index = self
            .at
            .and_then(|at| ORDER.iter().position(|stop| *stop == at));
        let taken: Vec<&str> = ORDER
            .iter()
            .filter(|stop| takes(&self.route, **stop, self.ready_already))
            .map(|stop| line_name(*stop))
            .collect();
        let label = t.line_label(&taken);
        el(&STYLES, "line")
            .tag("small")
            .attr("aria-label", label.clone())
            .on(div()
                .id(self.id)
                .role(Role::GenericContainer)
                .aria_label(label))
            .observed()
            .children(ORDER.iter().enumerate().map(|(i, stop)| {
                let skipped = !takes(&self.route, *stop, self.ready_already);
                let step = at_index.map(|at| match i.cmp(&at) {
                    std::cmp::Ordering::Less => "done",
                    std::cmp::Ordering::Equal => "now",
                    std::cmp::Ordering::Greater => "next",
                });
                el(&STYLES, "stop")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .when(skipped, |stop| stop.attr("data-skipped", "true"))
                    .when_some(step, |stop, step| stop.attr("data-step", step))
                    .when(i > 0, |stop| {
                        stop.child(
                            el(&STYLES, "sep")
                                .tag("svg")
                                .styling(Icon::new(IconName::Arrow).size(10.)),
                        )
                    })
                    .text(line_name(*stop))
            }))
    }
}

impl RenderOnce for ShipRouteLine {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.build()
    }
}

type OnRoute = Rc<dyn Fn(ShipRoute, &mut Window, &mut App)>;
type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// How Ship works: the stops as a path, in plain words for this route; a click on a stop's icon turns it on or off.
#[derive(IntoElement)]
pub struct ShipGuide {
    id: ElementId,
    route: ShipRoute,
    about: ShipAbout,
    ready_already: bool,
    reviewable: bool,
    on_route: Option<OnRoute>,
    on_ship: Option<Act>,
    on_close: Act,
}

impl ShipGuide {
    pub fn new(
        id: impl Into<ElementId>,
        route: ShipRoute,
        about: ShipAbout,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ShipGuide {
        ShipGuide {
            id: id.into(),
            route,
            about,
            ready_already: false,
            reviewable: true,
            on_route: None,
            on_ship: None,
            on_close: Rc::new(on_close),
        }
    }

    pub fn ready_already(mut self, ready_already: bool) -> ShipGuide {
        self.ready_already = ready_already;
        self
    }

    /// Whether a review can come first: without a reviewer, its stop can't be turned on, and says why.
    pub fn reviewable(mut self, reviewable: bool) -> ShipGuide {
        self.reviewable = reviewable;
        self
    }

    /// Turns a stop on or off for this Ship; without it, the stops are only read.
    pub fn on_route(
        mut self,
        on: impl Fn(ShipRoute, &mut Window, &mut App) + 'static,
    ) -> ShipGuide {
        self.on_route = Some(Rc::new(on));
        self
    }

    /// Ships on the route as it stands: offered once the route has changed here.
    pub fn on_ship(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ShipGuide {
        self.on_ship = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for ShipGuide {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.outputs.ship_button;
        let id = self.id;
        // The route it opened on: once it changes here, the dialog ends on the Ship it makes.
        let first = self.route;
        let opened = window.use_keyed_state((id.clone(), "opened"), cx, move |_, _| first);
        let opened = *opened.read(cx);
        let changed = !same_route(&self.route, &opened);
        let editable = self.on_route.is_some();
        let about = about_of(&self.about);
        let route = route_of(&self.route);
        let description = match editable {
            true => format!("{} {}", t.intro, t.intro_edit),
            false => t.intro.to_owned(),
        };
        let close = self.on_close.clone();
        let actions: Vec<AnyElement> = match (changed, self.on_ship.clone()) {
            (true, Some(ship)) => {
                let (close_one, close_two) = (close.clone(), close.clone());
                vec![
                    Button::new((id.clone(), "close"), t.close)
                        .on_click(move |_, window, cx| close_one(window, cx))
                        .into_any_element(),
                    Button::new((id.clone(), "ship"), t.ship_as(&route, &about))
                        .variant(ButtonVariant::Signal)
                        .on_click(move |_, window, cx| {
                            ship(window, cx);
                            close_two(window, cx);
                        })
                        .into_any_element(),
                ]
            }
            _ => {
                let close = close.clone();
                vec![
                    Button::new((id.clone(), "got-it"), t.got_it)
                        .variant(ButtonVariant::Signal)
                        .on_click(move |_, window, cx| close(window, cx))
                        .into_any_element(),
                ]
            }
        };
        let mut steps = Vec::new();
        for stop in ORDER {
            let on = takes(&self.route, stop, self.ready_already);
            let no_reviewer = stop == ShipStop::Review && !self.reviewable;
            let fixed = stop == ShipStop::Push
                || (stop == ShipStop::Ready && self.ready_already)
                || no_reviewer
                || !editable;
            let name = stop_name(stop);
            let why = match stop {
                _ if !editable => None,
                ShipStop::Push => Some(t.push_always),
                _ if no_reviewer => Some(t.no_reviewer),
                _ => None,
            };
            let mark = match (fixed, &self.on_route) {
                (false, Some(on_route)) => {
                    let said = match on {
                        true => t.skip(name),
                        false => t.bring_back(name),
                    };
                    let said_whole = said.clone();
                    let (to, on_route) = (toggled(&self.route, stop, !on), on_route.clone());
                    // Its `title` says the same, which is how the web describes it.
                    let (root, pointer) = Pressable {
                        description: Some(said.clone().into()),
                        pressed: Some(on),
                        on_click: Some(Rc::new(move |_, window, cx| on_route(to, window, cx))),
                        ..Pressable::new(
                            (
                                id.clone(),
                                SharedString::from(format!("stop-{}", stop.as_str())),
                            )
                                .into(),
                            said.into(),
                            forced::take(Kind::new("button")),
                        )
                    }
                    .build(window, cx);
                    el(&STYLES, "mark press")
                        .tag("button")
                        .attr("type", "button")
                        .attr("title", said_whole)
                        .attr("aria-pressed", if on { "true" } else { "false" })
                        .pointer(pointer)
                        .on(root)
                        .observed()
                        .element(Icon::new(icon_of(stop)).size(14.))
                }
                _ => el(&STYLES, "mark")
                    .tag("span")
                    .when_some(why, |mark, why| mark.attr("title", why))
                    .element(Icon::new(icon_of(stop)).size(14.)),
            };
            let said = match no_reviewer && !on {
                true => t.guide_no_reviewer(&about),
                false => t.guide(stop.as_str(), &route, &about, self.ready_already),
            };
            steps.push(
                el(&STYLES, "step")
                    .tag("li")
                    .on(div()
                        .id((
                            id.clone(),
                            SharedString::from(format!("step-{}", stop.as_str())),
                        ))
                        .role(Role::ListItem))
                    .observed()
                    .when(!on, |step| step.attr("data-skipped", "true"))
                    .child(mark)
                    .child(
                        el(&STYLES, "words")
                            .tag("span")
                            .child(
                                El::new().tag("b").text(name).when(!on, |b| {
                                    b.child(el(&STYLES, "off").tag("span").text(t.off))
                                }),
                            )
                            .child(El::new().tag("span").text(said)),
                    ),
            );
        }
        let mut dialog = Dialog::new(id.clone(), t.how_it_works, move |window, cx| {
            close(window, cx)
        })
        .description(description)
        .width(480.)
        .tall(true)
        .actions(actions)
        .child(
            el(&STYLES, "path")
                .tag("ol")
                .on(div().id((id.clone(), "path")).role(Role::List))
                .observed()
                .children(steps),
        );
        if changed && self.on_ship.is_some() {
            dialog = dialog.child(el(&STYLES, "foot").tag("p").text(t.for_this_ship));
        }
        dialog
    }
}

/// What a story's JSON gives a Ship, beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShipButtonProps {
    /// The route this Ship takes: as chosen for it, else the task's own.
    pub route: ShipRoute,
    pub about: ShipAbout,
    /// Whether a review can come first: without a reviewer, Review first stays off.
    pub reviewable: bool,
    /// Its pull request is ready for review already: Ready is no stop to skip.
    pub ready_already: bool,
    /// The route the person's Ships take unless they choose another.
    pub default_route: Option<ShipRoute>,
    /// Why it goes less far than their default, at the menu's foot.
    pub note: Option<SharedString>,
    /// Under way: what it is doing, in Ship's place, and the stop it is at.
    pub under_way: Option<UnderWay>,
    /// Under way at its merge stop, waiting on its checks: sunk into the card, nothing to press but its chevron.
    pub waiting: bool,
    pub disabled: bool,
}

impl Default for ShipButtonProps {
    fn default() -> ShipButtonProps {
        ShipButtonProps {
            route: ShipRoute::default(),
            about: ShipAbout::default(),
            reviewable: true,
            ready_already: false,
            default_route: None,
            note: None,
            under_way: None,
            waiting: false,
            disabled: false,
        }
    }
}

/// Ship, its route on it: the chevron sets the route, a hover says what it does, and How Ship works explains each stop.
#[derive(IntoElement)]
pub struct ShipButton {
    id: ElementId,
    props: ShipButtonProps,
    on_route: Option<OnRoute>,
    on_ship: Option<Act>,
    on_make_default: Option<Act>,
    on_skip_review: Option<Act>,
    style: StyleRefinement,
}

impl ShipButton {
    pub fn new(id: impl Into<ElementId>, props: ShipButtonProps) -> ShipButton {
        ShipButton {
            id: id.into(),
            props,
            on_route: None,
            on_ship: None,
            on_make_default: None,
            on_skip_review: None,
            style: StyleRefinement::default(),
        }
    }

    /// Changes the route: before Ship, for this Ship; under way, its route from here.
    pub fn on_route(
        mut self,
        on: impl Fn(ShipRoute, &mut Window, &mut App) + 'static,
    ) -> ShipButton {
        self.on_route = Some(Rc::new(on));
        self
    }

    /// Ships on the route. Without it, under way.
    pub fn on_ship(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ShipButton {
        self.on_ship = Some(Rc::new(on));
        self
    }

    pub fn on_make_default(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ShipButton {
        self.on_make_default = Some(Rc::new(on));
        self
    }

    /// Under way at its review: stops it, and the commits go up as they are.
    pub fn on_skip_review(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ShipButton {
        self.on_skip_review = Some(Rc::new(on));
        self
    }
}

impl Styled for ShipButton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ShipButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.outputs.ship_button;
        let id = self.id;
        let props = self.props;
        let guide = window.use_keyed_state((id.clone(), "guide"), cx, |_, _| false);
        let open_guide: Act = {
            let guide = guide.clone();
            Rc::new(move |_, cx| {
                guide.update(cx, |open, cx| {
                    *open = true;
                    cx.notify();
                })
            })
        };
        let route = props.route;
        let under_way = props.under_way.clone();
        let going = under_way.is_some();
        let on_route = self.on_route.clone();
        let call_route = move |route: ShipRoute, window: &mut Window, cx: &mut App| {
            if let Some(on) = &on_route {
                on(route, window, cx);
            }
        };

        // A pull request ready already can't go back to a draft: as far as a push is as far as Ready.
        let fars: Vec<ShipFar> = [ShipFar::Push, ShipFar::Ready, ShipFar::Merge]
            .into_iter()
            .filter(|far| {
                !(*far == ShipFar::Push
                    && (props.ready_already
                        || under_way.as_ref().is_some_and(|going| {
                            !matches!(going.at, ShipStop::Review | ShipStop::Push)
                        })))
            })
            .collect();
        let shown_far = match props.ready_already && route.far == ShipFar::Push {
            true => ShipFar::Ready,
            false => route.far,
        };
        let is_default = props
            .default_route
            .as_ref()
            .is_none_or(|default| same_route(&route, default));
        let about = about_of(&props.about);

        // The menu.
        let menu_id: ElementId = (id.clone(), "menu").into();
        let more = t.more;
        let mut children: Vec<AnyElement> = Vec::new();
        match &under_way {
            Some(going) => {
                if going.at == ShipStop::Review
                    && let Some(skip) = self.on_skip_review.clone()
                {
                    children.push(
                        MenuItem::new(t.skip_review)
                            .description(t.skip_review_note(&about))
                            .on_select(move |_, window, cx| skip(window, cx))
                            .into_any_element(),
                    );
                }
            }
            None => {
                let note = match (props.reviewable, route.review) {
                    (false, _) => t.no_reviewer.to_owned(),
                    (true, true) => t.review_on(&about),
                    (true, false) => t.review_off(&about),
                };
                let call = call_route.clone();
                children.push(
                    MenuSwitchItem::new(t.review_first, route.review)
                        .disabled(!props.reviewable)
                        .note(note)
                        .on_checked_change(move |review, window, cx| {
                            call(ShipRoute { review, ..route }, window, cx)
                        })
                        .into_any_element(),
                );
            }
        }
        {
            let call = call_route.clone();
            let offered = fars.clone();
            children.push(
                MenuSegments::new(
                    t.goes_as_far_as,
                    shown_far.as_str(),
                    fars.iter()
                        .map(|far| MenuSegment {
                            value: far.as_str().into(),
                            label: far_name(*far).into(),
                            description: Some(t.far_note(far.as_str(), &about).into()),
                        })
                        .collect(),
                )
                .on_change(move |picked, window, cx| {
                    if let Some(far) = offered.iter().find(|far| far.as_str() == picked.as_ref()) {
                        call(ShipRoute { far: *far, ..route }, window, cx);
                    }
                })
                .into_any_element(),
            );
        }
        if let (Some(default), Some(make)) = (&props.default_route, self.on_make_default.clone()) {
            let named = t.route_name(&route_of(default));
            children.push(MenuSeparator::new().into_any_element());
            children.push(
                MenuItem::new(t.make_default)
                    .disabled(is_default)
                    .description(match is_default {
                        true => t.is_default(&named),
                        false => t.instead_of(&named),
                    })
                    .on_select(move |_, window, cx| make(window, cx))
                    .into_any_element(),
            );
        }
        children.push(MenuSeparator::new().into_any_element());
        {
            let open = open_guide.clone();
            children.push(
                MenuItem::new(t.how_it_works)
                    .icon(IconName::Info)
                    .on_select(move |_, window, cx| open(window, cx))
                    .into_any_element(),
            );
        }

        // The main half: Ship over its route, or what it is doing.
        let label = el(&STYLES, "two")
            .tag("span")
            .child(El::new().tag("b").text(match &under_way {
                Some(going) => going.label.clone(),
                None => t.ship.into(),
            }))
            .child(
                ShipRouteLine::new((id.clone(), "line"), route)
                    .ready_already(props.ready_already)
                    .at(under_way.as_ref().map(|going| going.at))
                    .build(),
            );
        let signal = !going;
        let variant = match going {
            true => ButtonVariant::Default,
            false => ButtonVariant::Signal,
        };
        let main_props = ButtonProps {
            variant,
            disabled: props.disabled,
            ..ButtonProps::default()
        };
        // Its name is what it holds: its words, then the route line's.
        let taken: Vec<&str> = ORDER
            .iter()
            .filter(|stop| takes(&route, **stop, props.ready_already))
            .map(|stop| line_name(*stop))
            .collect();
        let said = match &under_way {
            Some(going) => going.label.clone(),
            None => t.ship.into(),
        };
        let name = format!("{said} {}", t.line_label(&taken));
        let main = if going {
            // Under way it says it is disabled (`aria-disabled`) and stays a button to read: `Button` has no way to
            // say that without `disabled`'s look, so its part of the module is drawn here.
            let (root, pointer) = Pressable::new(
                (id.clone(), "main").into(),
                name.clone().into(),
                forced::take(Kind::new("button")),
            )
            .build(window, cx);
            let mut half = div()
                .flex_1()
                .justify_center()
                .rounded_tr(px(0.))
                .rounded_br(px(0.));
            el(&BUTTON, "button default")
                .tag("button")
                .attr("aria-disabled", "true")
                .pointer(pointer)
                .on(root)
                .finish(|host| {
                    host.aria(Aria {
                        disabled: true,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
                })
                .refine(half.style())
                .element(label)
                .into_any_element()
        } else {
            let mut main = Button::new((id.clone(), "main"), t.ship)
                .aria_label(name)
                .props(main_props.clone())
                .content(label)
                .flex_1()
                .justify_center()
                .rounded_tr(px(0.))
                .rounded_br(px(0.));
            if let Some(ship) = self.on_ship.clone() {
                main = main.on_click(move |_, window, cx| ship(window, cx));
            }
            main.into_any_element()
        };
        let main = match going {
            true => main,
            false => {
                let open = open_guide.clone();
                let card = el(&STYLES, "says")
                    .tag("span")
                    .child(El::new().tag("span").text(t.says(
                        &route_of(&route),
                        &about,
                        props.ready_already,
                    )))
                    .element(
                        LinkButton::new((id.clone(), "how"), t.how_it_works)
                            .on_click(move |_, window, cx| open(window, cx)),
                    );
                HoverCard::new(
                    (id.clone(), "says"),
                    main,
                    card,
                    t.says(&route_of(&route), &about, props.ready_already),
                )
                .placement(Placement::Below)
                .align(Align::Center)
                .width(300.)
                .into_any_element()
            }
        };

        // The chevron, as `SplitButton` draws it.
        let theme = cx.theme().tokens;
        let (chevron_id, disabled) = ((id.clone(), "more"), props.disabled);
        let chevron = OpenWith(Box::new(move |opening: Opening| {
            let open = opening.expanded == Some(true);
            let (background, ink) = match (open, signal) {
                (true, true) => (Some(theme.signal_fill_pressed), theme.on_signal),
                (true, false) => (Some(theme.pressed_paper), theme.t_1),
                (false, true) => (None, theme.on_signal),
                (false, false) => (None, theme.t_3),
            };
            let button = Button::new(chevron_id, more)
                .props(ButtonProps {
                    variant,
                    size: ButtonSize::default(),
                    disabled,
                    ..ButtonProps::default()
                })
                .aria_label(more)
                .content(Icon::new(IconName::ChevronD).size(10.))
                // The chevron's press opens its menu and goes no further, as the web's stops it.
                .on_click(|_, _, cx| cx.stop_propagation())
                .flex_none()
                .justify_center()
                .px(px(0.))
                .w(px(28.))
                .when(!signal, |button| button.ml(px(-1.)))
                .rounded_tl(px(0.))
                .rounded_bl(px(0.))
                .text_color(colour(ink))
                .when_some(background, |button, background| {
                    button.bg(colour(background))
                })
                .when(signal, |button| {
                    button.shadow(vec![gpui_kit::BoxShadow {
                        offset: point(px(1.), px(0.)),
                        ..edge(0., wash(colour(theme.on_signal), 0.28))
                    }])
                });
            button.opening(opening)
        }));
        let mut menu = Menu::new(menu_id, chevron, more)
            .align(Align::End)
            .width(310.);
        if let (false, Some(note)) = (going, props.note.clone()) {
            menu = menu.note(note);
        }
        for child in children {
            menu = menu.child(child);
        }

        let group = el(&STYLES, "ship")
            .when(going, |ship| ship.class(&STYLES, "going"))
            .when(going && props.waiting, |ship| ship.class(&STYLES, "sunk"))
            .on(div().id(id.clone()).role(Role::Group))
            .observed()
            .finish(move |host| match going {
                true => host
                    .aria(Aria {
                        disabled: true,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element(),
                false => host.observe().into_any_element(),
            })
            .refine(&self.style)
            .element(main)
            .element(menu);

        let open = *guide.read(cx);
        // A consumer's `> *` (`.actions > * { flex: 1 1 0 }`) reaches it through this box, which it fills.
        let mut shown = El::new()
            .style("display", "flex")
            .style("flex-direction", "column")
            .element(group);
        if open {
            let off = guide.clone();
            let mut dialog = ShipGuide::new(
                (id.clone(), "guide"),
                route,
                props.about.clone(),
                move |_, cx| {
                    off.update(cx, |open, cx| {
                        *open = false;
                        cx.notify();
                    })
                },
            )
            .ready_already(props.ready_already)
            .reviewable(props.reviewable);
            if !going {
                let call = call_route.clone();
                dialog = dialog.on_route(call);
                if let Some(ship) = self.on_ship.clone() {
                    dialog = dialog.on_ship(move |window, cx| ship(window, cx));
                }
            }
            shown = shown.element(dialog);
        }
        shown
    }
}

/// `packages/ui/tests/outputs/ShipButton/shipRoutes.test.ts`: what a Ship's route says and does at each of its six
/// shapes: whether its review comes first, and whether it pushes, marks ready or merges.
#[cfg(test)]
mod tests {
    use super::*;

    fn about() -> ShipAbout {
        ShipAbout {
            commits: "2 commits".into(),
            to: "PR #820".into(),
            reviewer: Some("Sol".into()),
            theirs: false,
        }
    }

    fn route(review: bool, far: ShipFar) -> ShipRoute {
        ShipRoute { review, far }
    }

    fn routes() -> [ShipRoute; 6] {
        [
            route(true, ShipFar::Push),
            route(true, ShipFar::Ready),
            route(true, ShipFar::Merge),
            route(false, ShipFar::Push),
            route(false, ShipFar::Ready),
            route(false, ShipFar::Merge),
        ]
    }

    macro_rules! t {
        () => {
            &words().kit.outputs.ship_button
        };
    }

    fn guide(stop: ShipStop, one: ShipRoute, about: &ShipAbout, ready_already: bool) -> String {
        t!().guide(
            stop.as_str(),
            &route_of(&one),
            &about_of(about),
            ready_already,
        )
    }

    #[test]
    fn names_each_of_its_six_shapes() {
        let about = about();
        let named: Vec<String> = routes()
            .iter()
            .map(|one| t!().route_name(&route_of(one)))
            .collect();
        assert_eq!(
            named,
            [
                "Review and push",
                "Review and mark ready",
                "Review and merge",
                "Push now",
                "Push and mark ready",
                "Push and merge",
            ]
        );
        let shipped: Vec<String> = routes()
            .iter()
            .map(|one| t!().ship_as(&route_of(one), &about_of(&about)))
            .collect();
        assert_eq!(
            shipped,
            [
                "Review, then push",
                "Review, then mark ready",
                "Review, then merge",
                "Push 2 commits",
                "Push and mark ready",
                "Push and merge",
            ]
        );
    }

    #[test]
    fn says_what_it_will_do_whether_its_review_comes_first_and_how_far_it_goes() {
        let about = about();
        let says = |one: ShipRoute, ready_already: bool| {
            t!().says(&route_of(&one), &about_of(&about), ready_already)
        };
        assert_eq!(
            says(route(true, ShipFar::Push), false),
            "Ship reviews the 2 commits, then pushes them to PR #820."
        );
        assert_eq!(
            says(route(true, ShipFar::Merge), false),
            "Ship reviews the 2 commits, pushes them to PR #820, marks it ready for review, then merges it once the checks main requires pass."
        );
        assert_eq!(
            says(route(false, ShipFar::Ready), false),
            "Ship pushes the 2 commits to PR #820, then marks it ready for review."
        );
        assert_eq!(
            says(route(false, ShipFar::Merge), true),
            "Ship pushes the 2 commits to PR #820, then merges it once the checks main requires pass."
        );
        assert_eq!(
            says(route(false, ShipFar::Push), false),
            "Ship pushes the 2 commits to PR #820."
        );
    }

    #[test]
    fn says_what_each_stop_does_on_this_route_and_what_it_leaves_for_the_person() {
        let about = about();
        let theirs = ShipAbout {
            theirs: true,
            ..about.clone()
        };
        assert_eq!(
            guide(ShipStop::Review, route(true, ShipFar::Merge), &about, false),
            "Sol reads your 2 commits. If it finds something, the lead fixes it and it reads again."
        );
        assert_eq!(
            guide(
                ShipStop::Review,
                route(false, ShipFar::Merge),
                &about,
                false
            ),
            "Off for this Ship: the commits go up as they are."
        );
        assert_eq!(
            guide(ShipStop::Push, route(true, ShipFar::Merge), &about, false),
            "Once the review passes, the commits go up to PR #820. Nothing goes up before."
        );
        assert_eq!(
            guide(ShipStop::Push, route(false, ShipFar::Merge), &about, false),
            "The commits go up to PR #820 straight away."
        );
        assert_eq!(
            guide(ShipStop::Ready, route(false, ShipFar::Ready), &about, true),
            "The pull request is ready for review already."
        );
        assert_eq!(
            guide(ShipStop::Ready, route(false, ShipFar::Push), &about, false),
            "Off for this Ship: the pull request stays a draft, for you to mark ready later."
        );
        assert_eq!(
            guide(ShipStop::Ready, route(false, ShipFar::Ready), &about, false),
            "The pull request is marked ready, so people can review it and every check runs."
        );
        assert_eq!(
            guide(
                ShipStop::Merge,
                route(false, ShipFar::Merge),
                &theirs,
                false
            ),
            "Merged into main once someone else approves it and the checks main requires pass."
        );
        assert_eq!(
            guide(ShipStop::Merge, route(false, ShipFar::Merge), &about, false),
            "Merged into main as soon as the checks main requires pass."
        );
        assert_eq!(
            guide(
                ShipStop::Merge,
                route(false, ShipFar::Ready),
                &theirs,
                false
            ),
            "Off here: main needs someone else’s approval, so merging is up to them."
        );
        assert_eq!(
            guide(ShipStop::Merge, route(false, ShipFar::Ready), &about, false),
            "Off for this Ship: merging stays yours, one press when you’re ready."
        );
        assert_eq!(
            t!().guide_no_reviewer(&about_of(&about)),
            "This task has no reviewer, so the 2 commits go up as they are."
        );
    }

    #[test]
    fn says_what_each_far_stop_does_and_names_the_reviewer_or_its_absence() {
        let about = about();
        let theirs = ShipAbout {
            theirs: true,
            ..about.clone()
        };
        assert_eq!(
            t!().far_note("push", &about_of(&about)),
            "Pushed to PR #820, still a draft."
        );
        assert_eq!(
            t!().far_note("ready", &about_of(&theirs)),
            "Marked ready for review: someone else merges it."
        );
        assert_eq!(
            t!().far_note("ready", &about_of(&about)),
            "Marked ready for review."
        );
        assert_eq!(
            t!().far_note("merge", &about_of(&about)),
            "Merged once the checks main requires pass."
        );
        assert_eq!(
            t!().review_on(&about_of(&about)),
            "Sol reads the 2 commits first"
        );
        let nobody = ShipAbout {
            reviewer: None,
            ..about.clone()
        };
        assert_eq!(
            t!().review_on(&about_of(&nobody)),
            "Its reviewer reads the 2 commits first"
        );
        assert_eq!(
            t!().review_off(&about_of(&about)),
            "The 2 commits go up as they are"
        );
    }

    #[test]
    fn turns_each_stop_on_and_off_keeping_push_always_and_knows_two_routes_apart() {
        for one in routes() {
            assert_eq!(takes(&one, ShipStop::Review, false), one.review);
            assert!(takes(&one, ShipStop::Push, false));
            assert_eq!(
                takes(&one, ShipStop::Ready, false),
                one.far != ShipFar::Push
            );
            assert_eq!(
                takes(&one, ShipStop::Merge, false),
                one.far == ShipFar::Merge
            );
        }
        assert!(takes(&route(false, ShipFar::Push), ShipStop::Ready, true));

        assert_eq!(
            toggled(&route(false, ShipFar::Merge), ShipStop::Review, true),
            route(true, ShipFar::Merge)
        );
        assert_eq!(
            toggled(&route(true, ShipFar::Merge), ShipStop::Review, false),
            route(false, ShipFar::Merge)
        );
        let kept = route(true, ShipFar::Merge);
        assert_eq!(toggled(&kept, ShipStop::Push, false), kept);
        assert_eq!(
            toggled(&route(true, ShipFar::Merge), ShipStop::Ready, false),
            route(true, ShipFar::Push)
        );
        assert_eq!(
            toggled(&route(true, ShipFar::Push), ShipStop::Ready, true),
            route(true, ShipFar::Ready)
        );
        assert_eq!(
            toggled(&route(true, ShipFar::Ready), ShipStop::Merge, true),
            route(true, ShipFar::Merge)
        );
        assert_eq!(
            toggled(&route(true, ShipFar::Merge), ShipStop::Merge, false),
            route(true, ShipFar::Ready)
        );

        assert!(same_route(
            &route(true, ShipFar::Merge),
            &route(true, ShipFar::Merge)
        ));
        assert!(!same_route(
            &route(true, ShipFar::Merge),
            &route(false, ShipFar::Merge)
        ));
        assert!(!same_route(
            &route(true, ShipFar::Merge),
            &route(true, ShipFar::Ready)
        ));
    }
}
