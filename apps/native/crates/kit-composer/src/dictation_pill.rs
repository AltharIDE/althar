//! `composer/DictationPill`: dictation the person carries with them. They started talking in one thread's composer and
//! went to look at something else; what they say goes on being heard, and shows here, over whatever composer the
//! screen has (or at the bottom of the window where it has none), always saying whose it is.
//!
//! Small while it listens: how long, who it is for, the last of what was said, and Stop. It opens into a card with all
//! of it. Once written down it opens by itself, to read, change and send, there or where the person now is; one that
//! couldn't be written down waits, to try again. It keeps one width whatever it says, so it never jumps as words come
//! in: the newest words stay in sight and the oldest slide out at its start.
//!
//! What it doesn't do as the web does:
//!
//! - The card's words don't scroll to their end as they come in (`scrollTop = scrollHeight`): the card's words are
//!   drawn from their start, under the 144 px they are held to.
//! - The written text is the kit's `FieldArea`, dressed as the module's `.edit` (the well, no edge, 13 px), four rows
//!   tall: it takes the words it is first given, and tells a change through [`DictationPill::on_change`]; it doesn't
//!   grow past four rows with `field-sizing: content`, nor take words the consumer changes under it. gpui-base's
//!   textarea keeps 10 px at its right clear of words, so the field's right padding is left to it: its words wrap at
//!   400 px, 2 px short of the web's 402.
//! - `.tail`'s `mask-image` fade at the start of the words isn't drawn by the engine.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    css::{El, Module, el},
    foundations::IconName,
    primitives::{
        Button, ButtonSize, ButtonVariant, Field, IconButton, IconButtonSize, Problem, ProblemSize,
        Spinner, SpinnerSize,
    },
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px, relative,
};
use serde::Deserialize;

static STYLES: Module = Module::new("composer/DictationPill/DictationPill.module.css");

/// How the dictation stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DictationPillPhase {
    #[default]
    Listening,
    Writing,
    Written,
    Failed,
}

/// A button the pill offers beside its words: what it says, and whether it is busy sending.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DictationPillAction {
    pub label: SharedString,
    pub busy: bool,
}

/// What a story's JSON gives the pill, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DictationPillProps {
    pub phase: DictationPillPhase,
    /// Whose it is: "To the coordinator · althar".
    pub to: SharedString,
    /// How long it has listened, while it listens.
    pub elapsed: Option<SharedString>,
    /// How loud, latest last, while it listens.
    pub levels: Option<Vec<f32>>,
    /// What was heard so far; once written, the text to send.
    pub words: SharedString,
    /// How much couldn't be written down: "0:12".
    pub said: SharedString,
    /// Why it didn't send.
    pub error: Option<SharedString>,
    /// The shortcut that stops it.
    pub kbd: Option<SharedString>,
    /// Sends it where it was started; absent where it can't go from here.
    pub send: Option<DictationPillAction>,
    /// Moves it into the composer on screen instead.
    #[serde(rename = "move")]
    pub move_: Option<DictationPillAction>,
    /// Chooses where it goes, for what was said with no composer to say it to.
    pub place: Option<DictationPillAction>,
}

/// How many lines `words` take at 13 px in `room` px.
fn wrapped_lines(words: &str, room: f32, window: &mut Window) -> usize {
    if words.is_empty() {
        return 1;
    }
    let style = window.text_style();
    let run = style.to_run(words.len());
    window
        .text_system()
        .shape_text(
            SharedString::from(words.to_string()),
            px(13.),
            &[run],
            Some(px(room)),
            None,
        )
        .map(|lines| {
            lines
                .iter()
                .map(|line| line.wrap_boundaries().len() + 1)
                .sum()
        })
        .unwrap_or(1)
}

type On = Rc<dyn Fn(&mut Window, &mut App)>;
type OnChange = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// Dictation the person carries with them ([module docs](self)).
#[derive(IntoElement)]
pub struct DictationPill {
    id: ElementId,
    props: DictationPillProps,
    on_change: Option<OnChange>,
    on_stop: Option<On>,
    on_discard: Option<On>,
    on_back: Option<On>,
    on_keep: Option<On>,
    on_retry: Option<On>,
    on_send: Option<On>,
    on_move: Option<On>,
    on_place: Option<On>,
    on_throw: Option<On>,
}

macro_rules! handler {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        pub fn $name(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> DictationPill {
            self.$name = Some(Rc::new(on));
            self
        }
    };
}

impl DictationPill {
    pub fn new(id: impl Into<ElementId>, props: DictationPillProps) -> DictationPill {
        DictationPill {
            id: id.into(),
            props,
            on_change: None,
            on_stop: None,
            on_discard: None,
            on_back: None,
            on_keep: None,
            on_retry: None,
            on_send: None,
            on_move: None,
            on_place: None,
            on_throw: None,
        }
    }

    /// Changes the written text.
    pub fn on_change(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> DictationPill {
        self.on_change = Some(Rc::new(on));
        self
    }

    handler!(
        /// Stops listening, and writes it down.
        on_stop
    );
    handler!(
        /// Throws away what is being heard.
        on_discard
    );
    handler!(
        /// Goes back to the composer it was started in; absent where it was started with none.
        on_back
    );
    handler!(
        /// Closes it, leaving what was written in its composer.
        on_keep
    );
    handler!(on_retry);
    handler!(
        /// Sends it where it was started (`send`).
        on_send
    );
    handler!(
        /// Moves it into the composer on screen (`move`).
        on_move
    );
    handler!(
        /// Chooses where it goes (`place`).
        on_place
    );
    handler!(
        /// Throws away what was written down, where it has no composer to stay in.
        on_throw
    );
}

/// Calls a handler a button was pressed for.
fn pressed(on: &Option<On>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let on = on.clone();
    move |_, window, cx| {
        if let Some(on) = &on {
            on(window, cx);
        }
    }
}

impl RenderOnce for DictationPill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.composer.dictation_pill;
        let id = self.id.clone();
        let p = self.props.clone();
        let phase = p.phase;
        // Written, or not written, there is something to do: it opens by itself.
        let settled = matches!(
            phase,
            DictationPillPhase::Written | DictationPillPhase::Failed
        );
        let opened = window.use_keyed_state((id.clone(), "opened"), cx, |_, _| false);
        let open = *opened.read(cx) || settled;
        let set = {
            let opened = opened.clone();
            move |on: bool| {
                let opened = opened.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    opened.update(cx, |opened, _| *opened = on);
                    window.refresh();
                }
            }
        };
        let cell = |name: &str| -> ElementId { (id.clone(), name.to_string()).into() };

        let status = match phase {
            DictationPillPhase::Writing => Some(
                el(&STYLES, "state")
                    .tag("span")
                    .element(Spinner::new(cell("spinner")).size(SpinnerSize::Small))
                    .text(t.writing),
            ),
            DictationPillPhase::Listening => {
                let levels = p.levels.clone().unwrap_or_else(|| vec![0.; 12]);
                Some(
                    el(&STYLES, "state")
                        .tag("span")
                        .child(
                            el(&STYLES, "wave")
                                .tag("span")
                                .attr("aria-hidden", "true")
                                .children(levels.iter().map(|level| {
                                    El::new()
                                        .tag("i")
                                        .style("--l", format!("{}", level.clamp(0., 1.)))
                                })),
                        )
                        .child(
                            el(&STYLES, "time")
                                .tag("span")
                                .text(p.elapsed.clone().unwrap_or_default()),
                        ),
                )
            }
            _ => None,
        };

        if !open {
            let said = if p.words.is_empty() {
                if phase == DictationPillPhase::Listening {
                    t.nothing.into()
                } else {
                    SharedString::default()
                }
            } else {
                p.words.clone()
            };
            return el(&STYLES, "root pill")
                .on(div()
                    .id(cell("pill"))
                    .role(Role::Group)
                    .aria_label(p.to.clone()))
                // What its `carried` is kept by, from frame to frame: the card is another element, as the web's
                // `<section>` is, so opening it plays `carried` from its start.
                .id(cell("pill"))
                .observed()
                .children(status)
                .child(el(&STYLES, "to").tag("span").text(p.to.clone()))
                // The words open it too; the button after them says so to a screen reader.
                .child(
                    el(&STYLES, "tail")
                        .tag("button")
                        .attr("tabindex", "-1")
                        .attr("aria-hidden", "true")
                        .on(div().id(cell("tail")).on_click({
                            let open = set(true);
                            move |event, window, cx| open(event, window, cx)
                        }))
                        .child(el(&STYLES, "tailText").tag("span").text(said)),
                )
                .when(
                    phase == DictationPillPhase::Listening && self.on_stop.is_some(),
                    |pill| {
                        pill.element(
                            IconButton::new(cell("stop"), IconName::Square, t.stop)
                                .size(IconButtonSize::Small)
                                .when_some(p.kbd.clone(), |button, kbd| button.kbd(kbd))
                                .on_click(pressed(&self.on_stop)),
                        )
                    },
                )
                .element(
                    IconButton::new(cell("open"), IconName::ChevronU, t.open)
                        .size(IconButtonSize::Small)
                        .on_click(set(true)),
                )
                .into_any_element();
        }

        let theme = cx.theme().tokens;
        let button = |name: &str, label: SharedString, variant: ButtonVariant| {
            Button::new(cell(name), label)
                .size(ButtonSize::Small)
                .variant(variant)
        };
        let body = match phase {
            DictationPillPhase::Written => {
                let on_change = self.on_change.clone();
                // `field-sizing: content`: as tall as its words wrapped, to 180 px, as `.root`'s 440 px less its padding
                // and the field's own gives them room.
                let lines = wrapped_lines(&p.words, 440. - 22. - 16., window);
                let height = (lines as f32 * 13. * 1.5 + 12.).clamp(13. * 1.5 + 12., 180.);
                // `.edit`: the well, no edge, 13 px on 1.5, 6 px over 8 px, four rows.
                let edit = Field::area(cell("edit"))
                    .fixed()
                    .rows(4)
                    .default_value(p.words.to_string())
                    .aria_label(t.edit)
                    .on_change(move |text, window, cx| {
                        if let Some(on) = &on_change {
                            on(text, window, cx);
                        }
                    })
                    .w_full()
                    .bg(colour(theme.well))
                    .shadow(Vec::new())
                    .rounded(px(7.))
                    // gpui-base's textarea keeps 10 px at its right clear of words (`RIGHT_MARGIN`), which a
                    // `<textarea>` doesn't: the 8 px of padding on that side are left to it, so the words wrap at
                    // 400 px of the web's 402.
                    .pl(px(8.))
                    .pr(px(0.))
                    .py(px(6.))
                    .text_size(px(13.))
                    .line_height(relative(1.5))
                    .h(px(height));
                El::new().element(edit)
            }
            DictationPillPhase::Failed => El::new().element(Problem::new(
                cell("problem"),
                SharedString::from(t.failed(&p.said)),
            )),
            _ => {
                let words = el(&STYLES, "words").attr("aria-live", "off");
                if p.words.is_empty() {
                    words.child(el(&STYLES, "faint").tag("span").text(t.nothing))
                } else {
                    words.text(p.words.clone())
                }
            }
        };

        let mut foot = el(&STYLES, "foot").tag("footer");
        match phase {
            DictationPillPhase::Failed => {
                if self.on_discard.is_some() {
                    foot = foot.element(
                        button("discard", t.discard.into(), ButtonVariant::Quiet)
                            .on_click(pressed(&self.on_discard)),
                    );
                }
                foot = foot.child(el(&STYLES, "grow").tag("span"));
                if self.on_retry.is_some() {
                    foot = foot.element(
                        button("retry", t.retry.into(), ButtonVariant::Ink)
                            .on_click(pressed(&self.on_retry)),
                    );
                }
            }
            DictationPillPhase::Written => {
                let empty = p.words.trim().is_empty();
                if self.on_keep.is_some() {
                    foot = foot.element(
                        button("keep", t.keep.into(), ButtonVariant::Quiet)
                            .on_click(pressed(&self.on_keep)),
                    );
                }
                if self.on_throw.is_some() {
                    foot = foot.element(
                        button("throw", t.discard.into(), ButtonVariant::Quiet)
                            .on_click(pressed(&self.on_throw)),
                    );
                }
                foot = foot.child(el(&STYLES, "grow").tag("span"));
                if let Some(move_) = &p.move_ {
                    foot = foot.element(
                        button("move", move_.label.clone(), ButtonVariant::Default)
                            .on_click(pressed(&self.on_move)),
                    );
                }
                if let Some(place) = &p.place {
                    foot = foot.element(
                        button("place", place.label.clone(), ButtonVariant::Ink)
                            .disabled(empty)
                            .on_click(pressed(&self.on_place)),
                    );
                }
                if let Some(send) = &p.send {
                    foot = foot.element(
                        button("send", send.label.clone(), ButtonVariant::Ink)
                            .busy(send.busy)
                            .disabled(empty)
                            .on_click(pressed(&self.on_send)),
                    );
                }
            }
            _ => {
                let listening = phase == DictationPillPhase::Listening;
                if listening && self.on_discard.is_some() {
                    foot = foot.element(
                        button("discard", t.discard.into(), ButtonVariant::Quiet)
                            .on_click(pressed(&self.on_discard)),
                    );
                }
                foot = foot.child(el(&STYLES, "grow").tag("span"));
                if listening && self.on_stop.is_some() {
                    foot = foot.element(
                        button("stop", t.stop.into(), ButtonVariant::Ink)
                            .icon(IconName::Square)
                            .when_some(p.kbd.clone(), |button, kbd| button.kbd(kbd))
                            .on_click(pressed(&self.on_stop)),
                    );
                }
            }
        }

        el(&STYLES, "root card")
            .tag("section")
            .on(div()
                .id(cell("card"))
                .role(Role::Region)
                .aria_label(p.to.clone()))
            .id(cell("card"))
            .observed()
            .child(
                el(&STYLES, "head")
                    .tag("header")
                    .children(status)
                    .child(el(&STYLES, "to").tag("span").text(p.to.clone()))
                    .when(self.on_back.is_some(), |head| {
                        head.element(
                            button("back", t.back.into(), ButtonVariant::Quiet)
                                .on_click(pressed(&self.on_back)),
                        )
                    })
                    .when(!settled, |head| {
                        head.element(
                            IconButton::new(cell("close"), IconName::ChevronD, t.close)
                                .size(IconButtonSize::Small)
                                .on_click(set(false)),
                        )
                    }),
            )
            .child(body)
            .when_some(p.error.clone(), |card, error| {
                card.element(Problem::new(cell("error"), error).size(ProblemSize::Small))
            })
            .child(foot)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    //! The web has no test file for it: the stories' plays are the assertions (`WidthHolds`, `Opens`).

    use std::cell::RefCell;

    use gpui_kit::accesskit::Role;

    use super::*;
    use crate::harness::{app, click, frame, lines, open, with_role};

    const TO: &str = "To the coordinator · althar";
    const SAID: &str = "so the scroll on this task jumps back to the top every time a new message arrives, can you check whether the lead changed how the thread keeps its place";

    fn props() -> DictationPillProps {
        DictationPillProps {
            to: TO.into(),
            elapsed: Some("0:07".into()),
            levels: Some(vec![
                0.2, 0.5, 0.8, 0.4, 0.9, 0.6, 0.3, 0.7, 0.5, 0.2, 0.6, 0.4,
            ]),
            words: SAID.into(),
            kbd: Some("⌘⇧D".into()),
            ..DictationPillProps::default()
        }
    }

    fn pill(props: DictationPillProps) -> DictationPill {
        DictationPill::new("pill", props)
            .on_stop(|_, _| {})
            .on_discard(|_, _| {})
            .on_back(|_, _| {})
    }

    fn named(name: &str, cx: &mut gpui_kit::VisualTestContext) -> althar_kit::observe::Node {
        with_role(Role::Button, cx)
            .into_iter()
            .find(|node| {
                node.node
                    .label()
                    .is_some_and(|label| label.starts_with(name))
            })
            .unwrap_or_else(|| panic!("a button named {name}"))
    }

    #[test]
    fn opens_into_a_card_with_all_of_it() {
        let mut app = app();
        let cx = open(&mut app, |_, _| pill(props()).into_any_element());
        assert_eq!(with_role(Role::Group, cx).len(), 1);
        assert_eq!(with_role(Role::Group, cx)[0].node.label(), Some(TO));
        click(named("Show all of what you said", cx).bounds.center(), cx);
        // The button pressed is gone, so focus moves once the card is drawn, which draws it again: the frame after.
        frame(cx);
        let card = with_role(Role::Region, cx);
        assert_eq!(card.len(), 1);
        assert_eq!(card[0].node.label(), Some(TO));
        assert!(named("Stop and write it down", cx).bounds.size.width > px(0.));
        // Open by its own press, it folds back by its own close.
        click(named("Make it small", cx).bounds.center(), cx);
        assert!(with_role(Role::Region, cx).is_empty());
    }

    #[test]
    fn keeps_its_width_as_words_come_in() {
        let mut app = app();
        let said = Rc::new(RefCell::new(SharedString::from("so")));
        let cx = open(&mut app, {
            let said = said.clone();
            move |_, _| {
                pill(DictationPillProps {
                    words: said.borrow().clone(),
                    ..props()
                })
                .into_any_element()
            }
        });
        let width = with_role(Role::Group, cx)[0].bounds.size.width;
        let all: Vec<&str> = SAID.split(' ').collect();
        for n in 2..=all.len() {
            *said.borrow_mut() = all[..n].join(" ").into();
            frame(cx);
            assert_eq!(with_role(Role::Group, cx)[0].bounds.size.width, width);
        }
    }

    #[test]
    fn written_it_opens_by_itself_to_read_change_and_send() {
        let mut app = app();
        let sent = Rc::new(RefCell::new(0));
        let cx = open(&mut app, {
            let sent = sent.clone();
            move |_, _| {
                let sent = sent.clone();
                pill(DictationPillProps {
                    phase: DictationPillPhase::Written,
                    elapsed: None,
                    send: Some(DictationPillAction {
                        label: "Send to the coordinator".into(),
                        busy: false,
                    }),
                    move_: Some(DictationPillAction {
                        label: "Put it in this task".into(),
                        busy: false,
                    }),
                    ..props()
                })
                .on_keep(|_, _| {})
                .on_send(move |_, _| *sent.borrow_mut() += 1)
                .into_any_element()
            }
        });
        assert_eq!(with_role(Role::Region, cx).len(), 1);
        assert_eq!(with_role(Role::MultilineTextInput, cx).len(), 1);
        assert!(named("Put it in this task", cx).bounds.size.width > px(0.));
        // Written, there is nothing to fold it back to: no close.
        assert!(
            !with_role(Role::Button, cx)
                .iter()
                .any(|node| node.node.label() == Some("Make it small"))
        );
        click(named("Send to the coordinator", cx).bounds.center(), cx);
        assert_eq!(*sent.borrow(), 1);
    }

    #[test]
    fn what_couldnt_be_written_down_waits_to_try_again() {
        let mut app = app();
        let tried = Rc::new(RefCell::new(0));
        let cx = open(&mut app, {
            let tried = tried.clone();
            move |_, _| {
                let tried = tried.clone();
                DictationPill::new(
                    "pill",
                    DictationPillProps {
                        phase: DictationPillPhase::Failed,
                        elapsed: None,
                        said: "0:12".into(),
                        ..props()
                    },
                )
                .on_retry(move |_, _| *tried.borrow_mut() += 1)
                .into_any_element()
            }
        });
        assert!(
            lines(cx).iter().any(|line| line.contains("0:12")),
            "{:?}",
            lines(cx)
        );
        click(named("Try again", cx).bounds.center(), cx);
        assert_eq!(*tried.borrow(), 1);
    }

    #[test]
    fn a_pill_that_has_heard_nothing_says_so() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            pill(DictationPillProps {
                words: SharedString::default(),
                elapsed: Some("0:00".into()),
                ..props()
            })
            .into_any_element()
        });
        assert!(
            lines(cx)
                .iter()
                .any(|line| line == words().kit.composer.dictation_pill.nothing)
        );
    }

    #[test]
    fn stops_and_discards_where_it_listens_and_not_after() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            pill(DictationPillProps {
                phase: DictationPillPhase::Writing,
                elapsed: None,
                ..props()
            })
            .on_keep(|_, _| {})
            .into_any_element()
        });
        click(named("Show all of what you said", cx).bounds.center(), cx);
        assert!(!with_role(Role::Button, cx).iter().any(|node| {
            node.node
                .label()
                .is_some_and(|label| label.starts_with("Stop and"))
        }));
    }
}
