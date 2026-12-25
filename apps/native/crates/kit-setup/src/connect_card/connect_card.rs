//! `setup/ConnectCard`: connecting a code host or tracker, as a sign-in card: the service's mark, one heading, and
//! one thing to do. First the ways in, stacked, each saying what it needs from you; then each step of the way chosen
//! on its own, with a short pager saying how far along it is; and at the end what the connection can do, with a tick
//! on the mark once it is connected. What a step asks is the consumer's, made of the card's parts
//! ([`super::connect_parts`]).
//!
//! On its own, as a sign-in is, its head is centred under a large mark. Set in something that has a left edge
//! already, it starts there (`align: Start`): a small mark beside a heading.
//!
//! A step that replaces the one before fades in where it is, as the web's script motion has it.
//!
//! A step that replaces the one that had focus gives it to its heading, which says where the walk is: as the card is
//! first drawn or its step changes, where focus is on nothing or on what that frame took away.

use std::{rc::Rc, time::Instant};

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Brand, BrandChip, BrandMark, Icon, IconName},
    motion::{self, Transform, moved},
    observe::{Observe as _, ObservePart as _},
    primitives::{Heading, HeadingLevel, Pressable, VisuallyHidden},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    said::Said,
    step_focus::{Stepped, follows_steps},
};

static STYLES: Module = Module::new("setup/ConnectCard/ConnectCard.module.css");

/// How far along the way chosen: its steps, and the one it is on, from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct ConnectPager {
    pub steps: usize,
    pub at: usize,
}

/// Centred, on its own; or from the left edge of what it is set in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectCardAlign {
    #[default]
    Centre,
    Start,
}

/// A walk in to a service, one step at a time, as a sign-in card.
#[derive(IntoElement)]
pub struct ConnectCard {
    id: ElementId,
    brand: Option<Brand>,
    icon: Option<IconName>,
    title: SharedString,
    heading_level: HeadingLevel,
    line: Option<Said>,
    pager: Option<ConnectPager>,
    done: bool,
    foot: Option<Said>,
    align: ConnectCardAlign,
    children: Option<Vec<AnyElement>>,
    style: StyleRefinement,
}

impl ConnectCard {
    /// `title`: one heading: Connect GitHub, Type this code on GitHub.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> ConnectCard {
        ConnectCard {
            id: id.into(),
            brand: None,
            icon: None,
            title: title.into(),
            heading_level: HeadingLevel::H3,
            line: None,
            pager: None,
            done: false,
            foot: None,
            align: ConnectCardAlign::Centre,
            children: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn brand(mut self, brand: Brand) -> ConnectCard {
        self.brand = Some(brand);
        self
    }

    /// Without a brand, what the tile shows in place of the plug: a branch, for git.
    pub fn icon(mut self, icon: IconName) -> ConnectCard {
        self.icon = Some(icon);
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> ConnectCard {
        self.heading_level = level;
        self
    }

    /// A line under it: what it is for, or why it stopped working.
    pub fn line(mut self, line: impl Into<Said>) -> ConnectCard {
        self.line = Some(line.into());
        self
    }

    pub fn pager(mut self, pager: ConnectPager) -> ConnectCard {
        self.pager = Some(pager);
        self
    }

    /// Connected: a tick on the mark, and the pager filled.
    pub fn done(mut self, done: bool) -> ConnectCard {
        self.done = done;
        self
    }

    /// A quiet note at its foot, under a hairline: where what is given is kept.
    pub fn foot(mut self, foot: impl Into<Said>) -> ConnectCard {
        self.foot = Some(foot.into());
        self
    }

    pub fn align(mut self, align: ConnectCardAlign) -> ConnectCard {
        self.align = align;
        self
    }

    /// What the step asks.
    pub fn children(mut self, children: impl IntoIterator<Item = AnyElement>) -> ConnectCard {
        self.children = Some(children.into_iter().collect());
        self
    }
}

impl Styled for ConnectCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ConnectCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.connect_card;
        // A step replaced the one that had focus: the heading takes it, and says where the walk is.
        let title_focus = althar_kit::control::focus_handle(
            &ElementId::from((self.id.clone(), SharedString::from("title-focus"))),
            window,
            cx,
        );
        let fading =
            window.use_keyed_state((self.id.clone(), "fading"), cx, |_, _| None::<Instant>);
        let stepped = follows_steps(
            (self.id.clone(), "walk"),
            (self.title.clone(), self.pager.map(|pager| pager.at)),
            false,
            &title_focus,
            window,
            cx,
        );
        if stepped == Stepped::Replaced && !cx.reduce_motion() {
            let now = cx.background_executor().now();
            fading.update(cx, |since, _| *since = Some(now));
        }
        // A step replaced the one before: it fades in where it is, 4px up into its place, before it is first drawn.
        let now = cx.background_executor().now();
        let fade = fading.read(cx).and_then(|since| {
            let elapsed = now.saturating_duration_since(since);
            (!motion::ENTER.done(elapsed)).then(|| {
                let progress = motion::ENTER.progress(elapsed);
                Transform {
                    dy: motion::mix(4., 0., progress),
                    opacity: progress,
                    ..Transform::NONE
                }
            })
        });
        if fade.is_some() {
            window.request_animation_frame();
        }
        let start = self.align == ConnectCardAlign::Start;
        let size = if start {
            32.
        } else if self.pager.is_none() {
            52.
        } else {
            40.
        };
        let mut chip_wrap = el(&STYLES, "chipWrap")
            .tag("span")
            .child(el(&STYLES, "chip").styling({
                let chip = BrandChip::new(self.brand).size(size);
                match self.icon {
                    Some(icon) => chip.icon(icon),
                    None => chip,
                }
            }));
        if self.done {
            chip_wrap = chip_wrap.child(
                el(&STYLES, "tick")
                    .tag("span")
                    // Named as the web's motion names it, by its class: it pops in as the card is done.
                    .on(div().id((self.id.clone(), "tick")))
                    .finish(|tick| tick.part("tick").into_any_element())
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Check).size(10.)),
                    )
                    .element(VisuallyHidden::new(t.connected)),
            );
        }
        let done = self.done;
        let top = el(&STYLES, "top")
            .when(self.pager.is_some(), |top| top.class(&STYLES, "stepped"))
            .child(chip_wrap)
            .when_some(self.pager, |top, pager| {
                let mut pages = el(&STYLES, "pager")
                    .tag("span")
                    .element(VisuallyHidden::new(t.step(
                        (pager.at.min(pager.steps.saturating_sub(1)) + 1) as f64,
                        pager.steps as f64,
                    )));
                for index in 0..pager.steps {
                    pages = pages.child(
                        el(&STYLES, "page")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .when(done || index < pager.at, |page| page.class(&STYLES, "past"))
                            .when(!done && index == pager.at, |page| {
                                page.class(&STYLES, "now")
                            }),
                    );
                }
                top.child(pages)
            })
            .child(
                el(&STYLES, "title").tag("h3").styling(
                    Heading::new((self.id.clone(), "title"), self.heading_level, self.title)
                        .focus(&title_focus),
                ),
            )
            .when_some(self.line, |top, line| {
                top.child(line.into(el(&STYLES, "line").tag("p")))
            });
        el(&STYLES, "card")
            .id(self.id)
            .when(start, |card| {
                card.class(&STYLES, "start").attr("data-align", "start")
            })
            .refine(&self.style)
            // Always in the same wrapper, so what the card holds is one thing across a fade.
            .around(move |card| {
                let card = div().child(card);
                // Named as the web's motion names it, by its class.
                let card = card.played_part("card", fade.is_some());
                moved(div().child(card), fade.unwrap_or(Transform::NONE)).into_any_element()
            })
            .child(top)
            .when_some(self.children, |card, children| {
                card.child(
                    children
                        .into_iter()
                        .fold(el(&STYLES, "body"), |body, child| body.element(child)),
                )
            })
            .when_some(self.foot, |card, foot| {
                card.child(foot.into(el(&STYLES, "foot").tag("p")))
            })
    }
}

/// One way in.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectWayOption {
    pub id: SharedString,
    /// What it is: Continue with GitHub, Use gh's sign-in.
    pub title: SharedString,
    /// What it needs from you, or what it found: Signed in as balazs on this Mac.
    pub line: SharedString,
    /// Its glyph: the service's own mark, for its own sign-in, else an icon.
    #[serde(default)]
    pub brand: Option<Brand>,
    #[serde(default)]
    pub icon: Option<IconName>,
}

type Choose = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// The ways in, as wide buttons, stacked: each its glyph, what it is, and what it needs from you.
#[derive(IntoElement)]
pub struct ConnectWays {
    id: ElementId,
    label: SharedString,
    ways: Vec<ConnectWayOption>,
    on_choose: Option<Choose>,
}

impl ConnectWays {
    /// `label` is what the ways are, for a screen reader: Ways to connect GitHub.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        ways: Vec<ConnectWayOption>,
    ) -> ConnectWays {
        ConnectWays {
            id: id.into(),
            label: label.into(),
            ways,
            on_choose: None,
        }
    }

    /// Hears the way chosen, by its id.
    pub fn on_choose(
        mut self,
        on_choose: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ConnectWays {
        self.on_choose = Some(Rc::new(on_choose));
        self
    }
}

impl RenderOnce for ConnectWays {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut ways = el(&STYLES, "ways")
            .on(div()
                .id(self.id.clone())
                .role(Role::Group)
                .aria_label(self.label))
            .observed();
        for way in self.ways {
            let press_id: ElementId = (self.id.clone(), way.id.clone()).into();
            let chosen = way.id.clone();
            let on_choose = self.on_choose.clone();
            let (root, pointer) = Pressable {
                on_click: on_choose.map(|on_choose| {
                    Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        on_choose(&chosen, window, cx)
                    }) as _
                }),
                ..Pressable::new(
                    press_id.clone(),
                    format!("{} {}", way.title, way.line).into(),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            let glyph = match way.brand {
                Some(brand) => El::new()
                    .tag("svg")
                    .styling(BrandMark::new(brand).size(17.)),
                None => El::new()
                    .tag("svg")
                    .styling(Icon::new(way.icon.unwrap_or(IconName::Plug)).size(15.)),
            };
            ways = ways.child(
                el(&STYLES, "way")
                    .tag("button")
                    .id(press_id)
                    .pointer(pointer)
                    .on(root)
                    .finish(|button| button.observe().into_any_element())
                    .child(el(&STYLES, "wayGlyph").tag("span").child(glyph))
                    .child(
                        el(&STYLES, "wayWords")
                            .tag("span")
                            .child(el(&STYLES, "wayTitle").tag("span").text(way.title))
                            .child(el(&STYLES, "wayLine").tag("span").text(way.line)),
                    )
                    .child(
                        el(&STYLES, "wayChevron")
                            .tag("svg")
                            .styling(Icon::new(IconName::Chevron).size(11.)),
                    ),
            );
        }
        ways
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{
        InteractiveElement as _, IntoElement, ParentElement as _, Role, ScrollHandle,
        StatefulInteractiveElement as _, Styled as _, div, px,
    };

    use super::{ConnectCard, ConnectWayOption, ConnectWays};
    use crate::harness::{app, click, frame, nodes, open, press};
    use althar_kit::primitives::Button;

    /// The button that opens the walk goes as it opens, and the focus with it: the walk's heading takes it.
    #[test]
    fn its_heading_takes_the_focus_of_the_button_it_replaces() {
        let open_now = Rc::new(RefCell::new(false));
        let mut app = app();
        let state = open_now.clone();
        let cx = open(&mut app, move |_, _| {
            let opens = state.clone();
            match *state.borrow() {
                true => ConnectCard::new("card", "Connect Forgejo").into_any_element(),
                false => Button::new("connect", "Connect")
                    .on_click(move |_, window, _| {
                        *opens.borrow_mut() = true;
                        window.refresh();
                    })
                    .into_any_element(),
            }
        });
        press("Connect", cx);
        frame(cx);
        assert!(*open_now.borrow());
        assert!(
            cx.update(|window, _| window.focus_stands()),
            "the heading has the focus"
        );
    }

    /// Put down again, as by a press on nothing, its heading doesn't take the focus back: nothing that opened it is going.
    #[test]
    fn a_heading_whose_focus_is_put_down_lets_it_be() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ConnectCard::new("card", "Connect Forgejo").into_any_element()
        });
        for _ in 0..2 {
            frame(cx);
        }
        assert!(
            cx.update(|window, _| window.focus_stands()),
            "it opens on it"
        );
        cx.update(|window, cx| window.blur(cx));
        for _ in 0..3 {
            frame(cx);
        }
        assert!(!cx.update(|window, _| window.focus_stands()));
    }

    /// What takes the focus out of sight is scrolled to, as a browser does what it focuses.
    #[test]
    fn a_heading_that_takes_the_focus_out_of_sight_is_scrolled_to() {
        let open_now = Rc::new(RefCell::new(false));
        let scroll = ScrollHandle::new();
        let mut app = app();
        let (state, scrolls) = (open_now.clone(), scroll.clone());
        let cx = open(&mut app, move |_, _| {
            let opens = state.clone();
            let page = div()
                .id("page")
                .h(px(120.))
                .overflow_y_scroll()
                .track_scroll(&scrolls);
            match *state.borrow() {
                true => page
                    .child(div().h(px(600.)))
                    .child(ConnectCard::new("card", "Connect Forgejo")),
                false => page.child(Button::new("connect", "Connect").on_click(
                    move |_, window, _| {
                        *opens.borrow_mut() = true;
                        window.refresh();
                    },
                )),
            }
            .into_any_element()
        });
        press("Connect", cx);
        for _ in 0..3 {
            frame(cx);
        }
        assert!(scroll.offset().y < px(-500.), "{:?}", scroll.offset());
    }

    #[test]
    fn draws_a_plug_for_a_way_with_no_mark_or_icon_of_its_own_and_hands_on_the_way_chosen() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let said = heard.clone();
        let cx = open(&mut app, move |_, _| {
            let said = said.clone();
            ConnectWays::new(
                "ways",
                "Ways to connect Forgejo",
                vec![ConnectWayOption {
                    id: "token".into(),
                    title: "Paste a token".into(),
                    line: "Made on Forgejo".into(),
                    brand: None,
                    icon: None,
                }],
            )
            .on_choose(move |way, _, _| said.borrow_mut().push(way.to_string()))
            .into_any_element()
        });
        let found = nodes(cx);
        let group = found
            .iter()
            .find(|node| node.node.role() == Role::Group)
            .expect("the ways");
        assert_eq!(group.node.label(), Some("Ways to connect Forgejo"));
        let way = found
            .iter()
            .find(|node| {
                node.node.role() == Role::Button
                    && node
                        .node
                        .label()
                        .is_some_and(|name| name.starts_with("Paste a token"))
            })
            .expect("the way");
        click(way.bounds.center(), cx);
        assert_eq!(*heard.borrow(), ["token"]);
    }
}
