//! `home/Island`: Althar round the notch, as the island at the top of the screen: the mark on its left wing, how many
//! calls wait on the person on its right, a call just come in said beside the notch, and, opened (by pointing at it a
//! moment, or pressing the count), its sheet: an [`crate::EdgeSheet`] in ink.
//!
//! Its width eases to what it holds on the web (`transition: width`) and its sheet unfolds (`grid-template-rows`);
//! the kit's engine draws neither transition yet, so here they change at once. It is centred over the notch by
//! `translateX(-50%)`, a move by a share of itself, at the top of what holds it.

use std::{rc::Rc, time::Duration};

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Logo, ProjectMark},
    observe::ObservePart as _,
    primitives::{ClickHandler, LiveDot, Pressable, Provide, VisuallyHidden},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Task, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{InSection, ProjectRef};

static STYLES: Module = Module::new("home/Island/Island.module.css");

/// How long the pointer rests on it before it opens, and off it before it closes (`ISLAND_HOVER`).
pub const ISLAND_HOVER: (Duration, Duration) =
    (Duration::from_millis(200), Duration::from_millis(180));

/// A wing's width at rest, and saying a call.
const WING_REST: f32 = 36.;
const WING_SAY: f32 = 84.;
/// Its width open, at the least.
const OPEN_WIDTH: f32 = 360.;
/// Room for the count's every digit past the first.
const DIGIT: f32 = 7.;

/// Room for a kind's words beside its dot, roughly.
fn kind_width(kind: &str) -> f32 {
    26. + (kind.chars().count() as f32 * 6.6).ceil()
}

/// The notch the island is drawn round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct NotchSize {
    pub width: f32,
    pub height: f32,
}

/// A call just come in, said beside the notch.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct IslandSaying {
    pub project: ProjectRef,
    pub kind: SharedString,
}

/// What a story's JSON gives the island beside its sheet and handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IslandProps {
    pub notch: NotchSize,
    /// How many calls wait on you.
    pub waiting: u32,
    pub saying: Option<IslandSaying>,
    pub open: Option<bool>,
    pub default_open: bool,
}

/// What brings Althar's window forward.
type OpenApp = Rc<dyn Fn(&mut Window, &mut App)>;

/// What opens or closes it.
type SetOpen = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Althar round the notch.
#[derive(IntoElement)]
pub struct Island {
    id: ElementId,
    props: IslandProps,
    sheet: Option<AnyElement>,
    on_open_change: Option<SetOpen>,
    on_open_app: Option<OpenApp>,
    style: StyleRefinement,
}

impl Island {
    pub fn new(id: impl Into<ElementId>, props: IslandProps) -> Island {
        Island {
            id: id.into(),
            props,
            sheet: None,
            on_open_change: None,
            on_open_app: None,
            style: StyleRefinement::default(),
        }
    }

    /// Its sheet: an edge sheet in ink.
    pub fn sheet(mut self, sheet: impl IntoElement) -> Island {
        self.sheet = Some(sheet.into_any_element());
        self
    }

    pub fn on_open_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Island {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    /// Brings Althar's window forward, from the mark. Without it, the mark is decoration.
    pub fn on_open_app(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Island {
        self.on_open_app = Some(Rc::new(on));
        self
    }
}

impl Styled for Island {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What the island keeps: whether it is open where its caller doesn't say, and the wait to open or close it.
#[derive(Default)]
struct Kept {
    open: bool,
    later: Option<Task<()>>,
}

impl RenderOnce for Island {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.home.island;
        let id = self.id;
        let props = self.props;
        let default_open = props.default_open;
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, move |_, _| Kept {
            open: default_open,
            later: None,
        });
        let open = props.open.unwrap_or(kept.read(cx).open);
        let controlled = props.open.is_some();
        let set: SetOpen = {
            let kept = kept.clone();
            let on = self.on_open_change.clone();
            Rc::new(move |next, window, cx| {
                if !controlled {
                    kept.update(cx, |kept, _| kept.open = next);
                }
                if let Some(on) = &on {
                    on(next, window, cx);
                }
                window.refresh();
            })
        };
        let later = {
            let kept = kept.clone();
            let set = set.clone();
            move |next: bool, wait: Duration, window: &mut Window, cx: &mut App| {
                let set = set.clone();
                let task = window.spawn(cx, async move |cx| {
                    cx.background_executor().timer(wait).await;
                    cx.update(|window, cx| set(next, window, cx)).ok();
                });
                kept.update(cx, |kept, _| kept.later = Some(task));
            }
        };
        let said = props.saying.clone().filter(|_| !open);
        let quiet = props.waiting == 0 && said.is_none() && !open;
        let wing = WING_REST + DIGIT * (props.waiting.to_string().len() as f32 - 1.);
        let notch = props.notch;
        let width = match (&said, open, quiet) {
            (_, true, _) => OPEN_WIDTH.max(notch.width + 2. * wing),
            (Some(saying), false, _) => notch.width + 2. * WING_SAY.max(kind_width(&saying.kind)),
            (None, false, true) => notch.width,
            (None, false, false) => notch.width + 2. * wing,
        };
        let count = match props.waiting > 0 {
            true => text.waiting(props.waiting as f64),
            false => text.nothing.to_owned(),
        };
        let left = match (&said, &self.on_open_app) {
            (Some(saying), _) => el(&STYLES, "said")
                .tag("span")
                .id((
                    id.clone(),
                    SharedString::from(format!("said-{}", saying.project.seed)),
                ))
                // It comes in (`animation: said`): a part that moves, named as the web's capture names it.
                .on(div().id((
                    id.clone(),
                    SharedString::from(format!("said-{}", saying.project.seed)),
                )))
                .finish(|said| said.part("said").into_any_element())
                .element(
                    ProjectMark::new(saying.project.seed.clone(), saying.project.ink).size(14.),
                )
                .inline(VisuallyHidden::new(saying.project.name.clone())),
            (None, Some(open_app)) => {
                let open_app = open_app.clone();
                let (root, pointer) = Pressable {
                    on_click: Some(Rc::new(
                        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            open_app(window, cx)
                        },
                    ) as ClickHandler),
                    ..Pressable::new(
                        (id.clone(), "mark").into(),
                        text.open_app.into(),
                        forced::take(Kind::new("button")),
                    )
                }
                .build(window, cx);
                el(&STYLES, "mark")
                    .tag("button")
                    .attr("type", "button")
                    .pointer(pointer)
                    .on(root)
                    .observed()
                    .element(Logo::new().size(13.))
            }
            (None, None) => el(&STYLES, "mark")
                .tag("span")
                .element(Logo::new().size(13.)),
        };
        let pressing = {
            let set = set.clone();
            let kept = kept.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                kept.update(cx, |kept, _| kept.later = None);
                set(!open, window, cx);
            }
        };
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(pressing) as ClickHandler),
            expanded: Some(open),
            ..Pressable::new(
                (id.clone(), "count").into(),
                count.into(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        let count = el(&STYLES, "count")
            .tag("button")
            .attr("type", "button")
            .attr("aria-expanded", if open { "true" } else { "false" })
            .pointer(pointer)
            .on(root)
            .observed()
            .map(|count| match (&said, props.waiting > 0) {
                (Some(saying), _) => count.child(
                    el(&STYLES, "said")
                        .tag("span")
                        .id((
                            id.clone(),
                            SharedString::from(format!("kind-{}", saying.kind)),
                        ))
                        .on(div().id((
                            id.clone(),
                            SharedString::from(format!("kind-{}", saying.kind)),
                        )))
                        .finish(|said| said.part("said").into_any_element())
                        .element(
                            LiveDot::new((id.clone(), "ping"))
                                .signal(true)
                                .ping(true)
                                .urgent(true),
                        )
                        .child(El::new().tag("span").text(saying.kind.clone())),
                ),
                (None, true) => count
                    .element(LiveDot::new((id.clone(), "dot")).signal(true))
                    .child(El::new().tag("span").text(props.waiting.to_string())),
                (None, false) => count,
            });
        let (enter, leave) = (later.clone(), later);
        let host = div()
            .id(id.clone())
            .role(Role::Region)
            .aria_label(text.label)
            .on_hover(move |hovered, window, cx| match *hovered {
                true => enter(true, ISLAND_HOVER.0, window, cx),
                false => leave(false, ISLAND_HOVER.1, window, cx),
            });
        let mut classes = el(&STYLES, "island");
        if open {
            classes = classes.class(&STYLES, "open");
        }
        if quiet {
            classes = classes.class(&STYLES, "quiet");
        }
        classes
            .tag("section")
            .style("width", format!("{width}px"))
            .style("--notch-w", format!("{}px", notch.width))
            .style("--notch-h", format!("{}px", notch.height))
            .on(host)
            .observed()
            .refine(&self.style)
            .child(
                el(&STYLES, "bar")
                    .child(el(&STYLES, "wing").tag("span").child(left))
                    .child(el(&STYLES, "notch").tag("span"))
                    .child(el(&STYLES, "wing right").tag("span").child(count)),
            )
            .child(
                el(&STYLES, "sheet")
                    .attr("inert", if open { "false" } else { "true" })
                    .child(
                        el(&STYLES, "inner")
                            .when_some(self.sheet.filter(|_| open), |inner, sheet| {
                                inner.element(Provide::new(Rc::new(InSection), sheet))
                            }),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{IntoElement, ParentElement as _, Role, Styled as _, div, px};

    use super::{Island, IslandProps, NotchSize};
    use crate::harness::{app, nodes, open};

    /// What holds the island measures the island, not itself, and the island is drawn centred at its top: what the
    /// app's island window watches the pointer against (apps/native/crates/app/src/island.rs).
    #[test]
    fn is_measured_as_itself_and_drawn_centred_at_the_top_of_what_holds_it() {
        let mut app = app();
        let measured = Rc::new(Cell::new(None));
        let cx = open(&mut app, {
            let measured = measured.clone();
            move |_, _| {
                let measured = measured.clone();
                div()
                    .relative()
                    .w(px(600.))
                    .h(px(640.))
                    .on_children_prepainted(move |children, _, _| {
                        measured.set(children.first().copied());
                    })
                    .child(Island::new(
                        "island",
                        IslandProps {
                            notch: NotchSize {
                                width: 190.,
                                height: 32.,
                            },
                            waiting: 1,
                            open: Some(false),
                            ..IslandProps::default()
                        },
                    ))
                    .into_any_element()
            }
        });
        // The notch and a wing either side of it.
        let size = measured.get().expect("measured").size;
        assert_eq!((f32::from(size.width), f32::from(size.height)), (262., 32.));
        // The harness draws 16 px in from its window's corner.
        let drawn = nodes(cx)
            .iter()
            .find(|node| node.node.role() == Role::Region)
            .expect("the island's region")
            .bounds;
        assert_eq!(
            (f32::from(drawn.origin.x), f32::from(drawn.origin.y)),
            (16. + (600. - 262.) / 2., 16.)
        );
    }

    #[test]
    fn says_one_call_needs_you_in_the_island_with_its_mark_only_a_picture_where_nothing_opens_the_app()
     {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Island::new(
                "island",
                IslandProps {
                    notch: NotchSize {
                        width: 190.,
                        height: 32.,
                    },
                    waiting: 1,
                    ..IslandProps::default()
                },
            )
            .into_any_element()
        });
        let names: Vec<String> = nodes(cx)
            .iter()
            .filter(|node| node.node.role() == Role::Button)
            .map(|node| node.node.label().unwrap_or_default().to_owned())
            .collect();
        assert!(names.iter().any(|name| name == "1 needs you"));
        assert!(!names.iter().any(|name| name == "Open Althar"));
    }
}
