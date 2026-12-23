//! `thread/ComputerUse`: a task's use of this computer, under the turn at work. While it asks, one ask in violet: why,
//! in its lead's words, and what a yes lets it do, until its turn ends; Not now, or Allow for this turn. Once allowed,
//! a quiet card in a run's language: its dot, what it is doing now, Take over and Stop beside it, and the last picture
//! it took, which opens full size. Once it ends, the card stays, saying why.
//!
//! Not ported: the ask's `aria-describedby` (the scope's words), which `AskCard` has no way to carry.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    dom::Rhythm,
    forced::{self, Kind},
    foundations::{Icon, IconName, vocabulary::ComputerPhase},
    observe::Observe as _,
    primitives::{
        AskAnswered, AskCard, AskFoot, Button, ButtonSize, ButtonVariant, Kbd, LiveDot, Pressable,
        Problem, ProblemSize,
    },
};
use althar_kit_reads::{
    lightbox::{ImageView, natural_size, svg_of},
    save_picture::SavePicture,
    shell::{ImageRef, thread_shell},
};
use althar_words::{Part, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div,
};
use serde::{Deserialize, Serialize};

use crate::part::{IntoEl, lazy};

static STYLES: Module = Module::new("thread/ComputerUse/ComputerUse.module.css");

/// What the task asks, once a turn: whether it may use this computer, and why.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ComputerAsk {
    pub id: SharedString,
    /// Why, in its lead's words.
    pub reason: SharedString,
    /// A yes takes in the primary display too: it can't be shared on Linux with several displays.
    pub display: bool,
}

/// The person's answer to an ask.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct ComputerAnswer {
    pub ask: SharedString,
    pub allow: bool,
}

/// The last picture it took: of a window, named by its app, or of the display.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ComputerLatest {
    pub of: SharedString,
    pub image: ImageRef,
}

type OnAnswer = Rc<dyn Fn(ComputerAnswer, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// A task's use of this computer.
#[derive(IntoElement)]
pub struct ComputerUse {
    id: ElementId,
    phase: ComputerPhase,
    activity: SharedString,
    ask: Option<ComputerAsk>,
    answered: Option<ComputerAnswer>,
    latest: Option<ComputerLatest>,
    pending: Option<SharedString>,
    error: Option<SharedString>,
    stop_keys: Option<SharedString>,
    on_answer: Option<OnAnswer>,
    on_take_over: Option<Then>,
    on_resume: Option<Then>,
    on_stop: Option<Then>,
}

impl ComputerUse {
    /// Where it stands, and what it is doing now, or why it ended, in the session's words.
    pub fn new(
        id: impl Into<ElementId>,
        phase: ComputerPhase,
        activity: impl Into<SharedString>,
    ) -> ComputerUse {
        ComputerUse {
            id: id.into(),
            phase,
            activity: activity.into(),
            ask: None,
            answered: None,
            latest: None,
            pending: None,
            error: None,
            stop_keys: None,
            on_answer: None,
            on_take_over: None,
            on_resume: None,
            on_stop: None,
        }
    }

    /// What it asks, while it waits on the person.
    pub fn ask(mut self, ask: ComputerAsk) -> ComputerUse {
        self.ask = Some(ask);
        self
    }

    /// The person's answer to the ask, kept by the consumer while the session takes it: the ask folds to a line at
    /// once.
    pub fn answered(mut self, answered: ComputerAnswer) -> ComputerUse {
        self.answered = Some(answered);
        self
    }

    /// The last picture it took.
    pub fn latest(mut self, latest: ComputerLatest) -> ComputerUse {
        self.latest = Some(latest);
        self
    }

    /// A press on its way, in words, until the session says what came of it: Taking over…
    pub fn pending(mut self, pending: impl Into<SharedString>) -> ComputerUse {
        self.pending = Some(pending.into());
        self
    }

    /// What went wrong with the last answer or press.
    pub fn error(mut self, error: impl Into<SharedString>) -> ComputerUse {
        self.error = Some(error.into());
        self
    }

    /// The keys that stop it from anywhere, where the system lets Althar have them.
    pub fn stop_keys(mut self, keys: impl Into<SharedString>) -> ComputerUse {
        self.stop_keys = Some(keys.into());
        self
    }

    pub fn on_answer(
        mut self,
        on: impl Fn(ComputerAnswer, &mut Window, &mut App) + 'static,
    ) -> ComputerUse {
        self.on_answer = Some(Rc::new(on));
        self
    }

    pub fn on_take_over(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ComputerUse {
        self.on_take_over = Some(Rc::new(on));
        self
    }

    pub fn on_resume(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ComputerUse {
        self.on_resume = Some(Rc::new(on));
        self
    }

    pub fn on_stop(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ComputerUse {
        self.on_stop = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for ComputerUse {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// The picture's alt text and caption: of the window or the display it took.
fn pictured(latest: &ComputerLatest) -> ImageRef {
    let t = words().kit.thread.computer_use;
    let said = SharedString::from(t.latest(&latest.of));
    ImageRef {
        label: Some(said.clone()),
        alt: Some(latest.image.alt.clone().unwrap_or(said)),
        ..latest.image.clone()
    }
}

impl IntoEl for ComputerUse {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.computer_use;
        let id = self.id.clone();
        let root = el(&STYLES, "root")
            .tag("section")
            .attr("data-rhythm", Rhythm::Live.name())
            .on(div().id(id.clone()).role(Role::Region).aria_label(t.label))
            .observed();
        let ended = self.phase == ComputerPhase::Stopped;
        if ended {
            let activity = self.pending.clone().unwrap_or(self.activity.clone());
            return session(root, &self, activity, None, false, window, cx);
        }
        if let (Some(ask), Some(answered)) = (&self.ask, &self.answered)
            && answered.ask == ask.id
        {
            let said = if answered.allow {
                t.allowed
            } else {
                t.declined
            };
            return root.element(
                AskAnswered::new((id, "answered"), said)
                    .denied(!answered.allow)
                    .focus_on_mount(true),
            );
        }
        if let Some(ask) = self.ask.clone() {
            return root.element(asking(&self, ask));
        }
        let busy = self.pending.is_some();
        let activity = self.pending.clone().unwrap_or(self.activity.clone());
        let latest = match busy {
            true => None,
            false => self.latest.clone(),
        };
        session(root, &self, activity, latest, busy, window, cx)
    }
}

/// The one ask: why, what a yes lets it do and how to stop it, and the answers.
fn asking(this: &ComputerUse, ask: ComputerAsk) -> AskCard {
    let t = words().kit.thread.computer_use;
    let id = this.id.clone();
    let mut card = AskCard::new(
        (id.clone(), "ask"),
        IconName::Computer,
        SharedString::from(t.kicker),
    )
    .what(ask.reason.clone())
    .child(el(&STYLES, "scope").tag("p").text(t.scope(ask.display)));
    if let Some(error) = this.error.clone() {
        card = card.child(
            el(&STYLES, "problem")
                .style("display", "inline-flex")
                .styling(Problem::new((id.clone(), "problem"), error).size(ProblemSize::Small)),
        );
    }
    let answer = |allow: bool| {
        let (on, ask) = (this.on_answer.clone(), ask.id.clone());
        move |_: &_, window: &mut Window, cx: &mut App| {
            if let Some(on) = &on {
                on(
                    ComputerAnswer {
                        ask: ask.clone(),
                        allow,
                    },
                    window,
                    cx,
                );
            }
        }
    };
    let mut foot = AskFoot::new()
        .child(
            Button::new((id.clone(), "not-now"), t.not_now)
                .variant(ButtonVariant::Quiet)
                .on_click(answer(false)),
        )
        .child(
            Button::new((id.clone(), "allow"), t.allow)
                .variant(ButtonVariant::Signal)
                .on_click(answer(true)),
        );
    if let Some(keys) = this.stop_keys.clone() {
        let mut stops = el(&STYLES, "stops").tag("span");
        for part in t.stops_it(keys) {
            stops = match part {
                Part::Words(words) => stops.text(words.to_string()),
                Part::Item(keys) => stops.element(Kbd::new(keys)),
            };
        }
        foot = foot.child(stops);
    }
    card.child(foot)
}

/// The session: what it does now, the person's ways to take it back, and its last picture. Once it ends, why.
fn session(
    root: El,
    this: &ComputerUse,
    activity: SharedString,
    latest: Option<ComputerLatest>,
    busy: bool,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let t = words().kit.thread.computer_use;
    let id = this.id.clone();
    let ended = this.phase == ComputerPhase::Stopped;
    let mark = match this.phase {
        ComputerPhase::Active | ComputerPhase::Asking => el(&STYLES, "mark")
            .tag("span")
            .element(LiveDot::new((id.clone(), "dot"))),
        ComputerPhase::Paused => el(&STYLES, "mark")
            .tag("span")
            .glyph(Icon::new(IconName::Pause).size(12.)),
        ComputerPhase::Stopped => el(&STYLES, "mark")
            .tag("span")
            .glyph(Icon::new(IconName::Computer).size(13.)),
    };
    let mut head = el(&STYLES, "head").child(mark).child(
        el(&STYLES, "main")
            .child(el(&STYLES, "name").tag("span").text(t.name))
            .child(
                el(&STYLES, "activity")
                    .tag("output")
                    .on(div().id((id.clone(), "activity")).role(Role::Status))
                    .finish(|activity| {
                        activity
                            .aria(Aria {
                                live: Some(Live::Polite),
                                ..Aria::default()
                            })
                            .observe()
                            .into_any_element()
                    })
                    .text(activity),
            ),
    );
    if !ended {
        let mut acts = el(&STYLES, "acts");
        if this.phase == ComputerPhase::Paused {
            if let Some(on) = this.on_resume.clone() {
                acts = acts.element(
                    Button::new((id.clone(), "resume"), t.resume)
                        .size(ButtonSize::Small)
                        .disabled(busy)
                        .on_click(move |_, window, cx| on(window, cx)),
                );
            }
        } else if let Some(on) = this.on_take_over.clone() {
            acts = acts.element(
                Button::new((id.clone(), "take-over"), t.take_over)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet)
                    .disabled(busy)
                    .on_click(move |_, window, cx| on(window, cx)),
            );
        }
        if let Some(on) = this.on_stop.clone() {
            let mut stop = Button::new((id.clone(), "stop"), t.stop)
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Quiet)
                .on_click(move |_, window, cx| on(window, cx));
            if let Some(keys) = this.stop_keys.clone() {
                stop = stop.kbd(keys);
            }
            acts = acts.element(stop);
        }
        head = head.child(acts);
    }
    let mut card = el(&STYLES, if ended { "card ended" } else { "card" }).child(head);
    if let Some(latest) = latest {
        card = card.child(figure(&id, latest, window, cx));
    }
    let mut root = root.child(card);
    if let Some(error) = this.error.clone() {
        root = root.element(Problem::new((id, "error"), error).size(ProblemSize::Small));
    }
    root
}

/// The picture in `.picture`'s 200px, whole. One taller than that is as wide as its shape leaves it at that height
/// (`width: auto` under a `max-height: 100%`), or as its card is where that is narrower, which the engine doesn't work
/// out from the picture.
fn shot(image: ImageRef) -> El {
    const TALL: f32 = 200.;
    let natural = image
        .src
        .as_deref()
        .and_then(svg_of)
        .and_then(|svg| natural_size(&svg))
        .or(image.width.zip(image.height));
    // `.picture .shot` has a `transition` of its own, which leaves out the opacity a picture fades in by.
    let shown = ImageView::new(image)
        .loaded(true)
        .class(&STYLES, "shot")
        .el();
    match natural {
        Some((width, height)) if height > TALL => shown
            .style("width", format!("{}px", width * TALL / height))
            .style("aspect-ratio", format!("{width} / {height}")),
        _ => shown,
    }
}

/// Its last picture, in a recess under the card's row; it opens full size where the shell opens images.
fn figure(id: &ElementId, latest: ComputerLatest, window: &mut Window, cx: &mut App) -> El {
    let t = words().kit.thread.computer_use;
    let image = pictured(&latest);
    let caption = SharedString::from(t.latest(&latest.of));
    let picture_id: ElementId = (id.clone(), "picture").into();
    let save = SavePicture::new((id.clone(), "save"), image.clone()).into_el(window, cx);
    // The web's `<figure>` is no node of its tree: it names nothing the caption doesn't.
    let figure = el(&STYLES, "latest").tag("figure");
    let figure = match thread_shell().open_image.clone() {
        Some(open) => figure.element(lazy({
            let (image, of) = (image, latest.of.clone());
            move |window, cx| {
                let label = SharedString::from(words().kit.thread.computer_use.view(&of));
                let forced = forced::take(Kind::new("button").attr("aria-label", &label));
                let mut pressable = Pressable::new(picture_id.clone(), label, forced);
                let shown = image.clone();
                pressable.on_click = Some(Rc::new(move |_, window, cx| {
                    open(shown.clone(), Some(vec![shown.clone()]), window, cx)
                }));
                let (root, pointer) = pressable.build(window, cx);
                el(&STYLES, "picture opens")
                    .tag("button")
                    .id(picture_id.clone())
                    .pointer(pointer)
                    .on(root)
                    .observed()
                    .child(shot(image.clone()))
            }
        })),
        None => figure.child(el(&STYLES, "picture").tag("span").child(shot(image))),
    };
    let figure = match save {
        Some(save) => figure.child(save.class(&STYLES, "save")),
        None => figure,
    };
    figure.child(el(&STYLES, "caption").tag("figcaption").text(caption))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_captioned_by_what_it_is_of() {
        let latest = ComputerLatest {
            of: "Reader".into(),
            image: ImageRef::default(),
        };
        let image = pictured(&latest);
        let said = words().kit.thread.computer_use.latest("Reader");
        assert_eq!(image.label.as_deref(), Some(said.as_str()));
        assert_eq!(image.alt.as_deref(), Some(said.as_str()));
    }

    #[test]
    fn a_picture_with_words_of_its_own_keeps_them() {
        let latest = ComputerLatest {
            of: "Reader".into(),
            image: ImageRef {
                alt: Some("A report".into()),
                ..ImageRef::default()
            },
        };
        assert_eq!(pictured(&latest).alt.as_deref(), Some("A report"));
    }
}
