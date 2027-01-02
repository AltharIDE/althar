//! `thread/Relayed`: what the coordinator passed on to a task's lead: an ask, on the person's side, as what they say
//! is, since it is what they asked the coordinator for. What it is in a line, three lines of the rest, and all of it
//! on a click where there is more, with Althar's mark printed faint in its corner, coming up dot by dot.
//!
//! Whether the three lines cut the words short is read as the web reads it (`scrollHeight > clientHeight + 1`): the
//! markdown's height as it is laid out, against the box that holds it. Where nothing has been laid out yet it says
//! yes, so the rest is never out of reach. The fade of the last line (`mask-image`) is not drawn by the engine yet.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    foundations::HalftoneMark,
    primitives::LinkButton,
};
use althar_kit_reads::markdown::Markdown;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId,
    InteractiveElement as _, IntoElement, LayoutId, Pixels, RenderOnce, SharedString, Window, div,
};

use crate::part::{IntoEl, lazy, within_share};

static STYLES: Module = Module::new("thread/Relayed/Relayed.module.css");

/// What the coordinator passed on.
#[derive(IntoElement)]
pub struct Relayed {
    id: ElementId,
    title: Option<SharedString>,
    body: SharedString,
}

impl Relayed {
    /// `body` is what it passed on, as markdown.
    pub fn new(id: impl Into<ElementId>, body: impl Into<SharedString>) -> Relayed {
        Relayed {
            id: id.into(),
            title: None,
            body: body.into(),
        }
    }

    /// What it is, in a few words, where it says: One more round.
    pub fn title(mut self, title: Option<impl Into<SharedString>>) -> Relayed {
        self.title = title.map(Into::into).filter(|title| !title.is_empty());
        self
    }
}

impl RenderOnce for Relayed {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// Whether the words, `content` tall, are cut short by the box `client` that holds them: `scrollHeight` over
/// `clientHeight + 1`. Before either has been laid out, or where the box has no height, they are.
pub fn is_cut(content: Option<Pixels>, client: Option<Pixels>) -> bool {
    match (content, client) {
        (Some(content), Some(client)) => {
            client <= Pixels::ZERO || content > client + Pixels::from(1.)
        }
        _ => true,
    }
}

impl IntoEl for Relayed {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.relayed;
        let id = self.id;
        let all = window.use_keyed_state((id.clone(), "relayed-all"), cx, |_, _| false);
        let open = *all.read(cx);
        // The heights it is read from, and what it said the last time it was clamped.
        let seen = window.use_keyed_state((id.clone(), "relayed-seen"), cx, |_, _| {
            Rc::new(Seen::default())
        });
        let seen = seen.read(cx).clone();
        if !open {
            seen.cut.set(is_cut(seen.content.get(), seen.client.get()));
        }
        let cut = seen.cut.get();

        let class = match (open, cut) {
            (true, _) => "body",
            (false, true) => "clamp cut",
            (false, false) => "clamp",
        };
        let shown = el(&STYLES, class)
            .id((id.clone(), "shown"))
            .on(div().id((id.clone(), "shown")))
            .finish({
                let client = seen.client.clone();
                move |host| {
                    Measure {
                        child: host.into_any_element(),
                        into: client,
                    }
                    .into_any_element()
                }
            })
            .element(Measure {
                child: Markdown::new((id.clone(), "body"), self.body).into_any_element(),
                into: seen.content.clone(),
            });

        let mut foot = el(&STYLES, "foot");
        if open || cut {
            let link: ElementId = (id.clone(), "all").into();
            let label = if open { t.show_less } else { t.show_all };
            foot = foot.element(lazy(move |_, _| {
                LinkButton::new(link, label)
                    .expanded(open)
                    .on_click(move |_, _, cx| {
                        all.update(cx, |all, cx| {
                            *all = !*all;
                            cx.notify();
                        })
                    })
            }));
        }

        let mut words_el = el(&STYLES, "words");
        if let Some(title) = self.title {
            // `.title::first-letter`'s `text-transform: uppercase`, which the engine has no such part for.
            let mut letters = title.chars();
            let title: SharedString = match letters.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), letters.as_str()).into(),
                None => title,
            };
            words_el = words_el.child(el(&STYLES, "title").tag("p").text(title));
        }
        el(&STYLES, "relayed")
            .child(el(&STYLES, "from").tag("p").text(t.from))
            .child(
                within_share(el(&STYLES, "bubble"), (id.clone(), "bubble"), None, false)
                    .child(
                        el(&STYLES, "mark")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .element(HalftoneMark::new((id, "mark")).size(64.).rise(true)),
                    )
                    .child(words_el.child(shown).child(foot)),
            )
    }
}

/// What it has seen of itself as it was laid out.
#[derive(Default)]
struct Seen {
    /// The markdown's own height.
    content: Rc<Cell<Option<Pixels>>>,
    /// The box that holds it.
    client: Rc<Cell<Option<Pixels>>>,
    cut: Cell<bool>,
}

/// An element, its height kept as it is laid out: a height that changes asks for another frame, which reads it again.
struct Measure {
    child: AnyElement,
    into: Rc<Cell<Option<Pixels>>>,
}

impl Element for Measure {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.into.replace(Some(bounds.size.height)) != Some(bounds.size.height) {
            window.refresh();
        }
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::is_cut;

    #[test]
    fn it_is_cut_where_the_words_are_taller_than_their_box_by_more_than_a_pixel() {
        assert!(is_cut(Some(px(90.)), Some(px(65.))));
        assert!(!is_cut(Some(px(65.5)), Some(px(65.))));
        assert!(!is_cut(Some(px(40.)), Some(px(40.))));
    }

    #[test]
    fn it_is_cut_where_nothing_can_be_measured_so_the_rest_is_never_out_of_reach() {
        assert!(is_cut(None, None));
        assert!(is_cut(Some(px(40.)), None));
        assert!(is_cut(Some(px(40.)), Some(px(0.))));
    }
}

#[cfg(test)]
mod window_tests {
    use althar_kit::css::El;
    use gpui_kit::{AnyElement, IntoElement as _, ParentElement as _, Role, Styled as _, div, px};

    use super::Relayed;

    /// In a column as wide as a thread's, which the bubble's share is of.
    trait InColumn {
        fn in_column(self) -> AnyElement;
    }

    impl InColumn for El {
        fn in_column(self) -> AnyElement {
            div().w(px(700.)).child(self).into_any_element()
        }
    }
    use crate::{
        flow_test::{app, open, says},
        part::IntoEl as _,
    };

    #[test]
    fn it_says_what_was_passed_on_under_who_it_is_from() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            Relayed::new("relayed", "they want it live")
                .title(Some("one more round"))
                .into_el(window, cx)
                .in_column()
        });
        assert!(says("From the coordinator", cx));
        assert!(says("One more round", cx));
        assert!(says("they want it live", cx));
    }

    #[test]
    fn it_stands_without_a_title() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            Relayed::new("relayed", "Only the words.")
                .title(None::<&str>)
                .into_el(window, cx)
                .in_column()
        });
        assert!(says("Only the words.", cx));
    }

    #[test]
    fn it_offers_no_show_all_where_the_words_fit_in_their_three_lines() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            Relayed::new("relayed", "They’d like the bar hidden by default.")
                .title(None::<&str>)
                .into_el(window, cx)
                .in_column()
        });
        assert!(crate::flow_test::named(Role::Button, "Show all", cx).is_none());
    }
}
