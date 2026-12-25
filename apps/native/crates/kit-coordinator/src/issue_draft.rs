//! `coordinator/IssueDraft`: an issue the coordinator drafted for the person's tracker, on a card they read, edit and
//! file, or discard; filed or discarded, one line saying so.

use std::{cell::Cell, rc::Rc};

use althar_kit::half_written::{half_written, keep_half_written};
use althar_kit::{
    css::{El, Module, el},
    dom::{Rhythm, focus_quietly, safe_href},
    foundations::{Brand, BrandMark},
    primitives::{
        Button, ButtonVariant, Field, FieldError, Form, Heading, HeadingLevel, LinkButton, Problem,
        ProblemSize, Provide, after_frame,
    },
};
use althar_words::{Part, words};
use gpui_kit::{
    App, ElementId, Entity, InteractiveElement as _, IntoElement, KeyDownEvent, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("coordinator/IssueDraft/IssueDraft.module.css");

const LONG_CHARS: usize = 360;
const LONG_LINES: usize = 6;

/// Where a draft stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IssueDraftState {
    #[default]
    Pending,
    Waiting,
    Filing,
    Failed,
    Uncertain,
    Filed,
    Discarded,
}

/// What an edit saved says.
#[derive(Clone, Debug, PartialEq)]
pub struct IssueDraftEdit {
    pub title: SharedString,
    pub body: SharedString,
    pub labels: Vec<SharedString>,
}

/// The issue as filed.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FiledIssue {
    pub key: SharedString,
    pub href: SharedString,
}

/// What a story's JSON gives it beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueDraftProps {
    pub mark: Brand,
    pub source: SharedString,
    pub container: SharedString,
    pub title: SharedString,
    pub body: SharedString,
    pub labels: Vec<SharedString>,
    #[serde(default)]
    pub priority: Option<SharedString>,
    #[serde(default)]
    pub details: Vec<SharedString>,
    #[serde(default)]
    pub left_off: Vec<SharedString>,
    #[serde(default)]
    pub direct: bool,
    #[serde(default)]
    pub state: IssueDraftState,
    #[serde(default)]
    pub error: Option<SharedString>,
    #[serde(default)]
    pub waiting_until: Option<SharedString>,
    #[serde(default)]
    pub issue: Option<FiledIssue>,
    #[serde(default)]
    pub saving: bool,
    /// The change that was being saved didn't go through: the form stays, on what the person wrote.
    #[serde(default)]
    pub refused: bool,
    /// What is half written in it is kept under this name while it isn't drawn, its own among every card's.
    #[serde(default)]
    pub memory: Option<SharedString>,
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnChange = Rc<dyn Fn(&IssueDraftEdit, &mut Window, &mut App)>;

/// The draft.
#[derive(IntoElement)]
pub struct IssueDraft {
    id: ElementId,
    props: IssueDraftProps,
    on_file: Option<Then>,
    on_change: Option<OnChange>,
    on_discard: Option<Then>,
    on_always_at_once: Option<Then>,
    on_always_ask: Option<Then>,
}

impl IssueDraft {
    pub fn new(id: impl Into<ElementId>, props: IssueDraftProps) -> IssueDraft {
        IssueDraft {
            id: id.into(),
            props,
            on_file: None,
            on_change: None,
            on_discard: None,
            on_always_at_once: None,
            on_always_ask: None,
        }
    }

    pub fn on_file(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> IssueDraft {
        self.on_file = Some(Rc::new(on));
        self
    }

    pub fn on_change(
        mut self,
        on: impl Fn(&IssueDraftEdit, &mut Window, &mut App) + 'static,
    ) -> IssueDraft {
        self.on_change = Some(Rc::new(on));
        self
    }

    pub fn on_discard(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> IssueDraft {
        self.on_discard = Some(Rc::new(on));
        self
    }

    pub fn on_always_at_once(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> IssueDraft {
        self.on_always_at_once = Some(Rc::new(on));
        self
    }

    pub fn on_always_ask(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> IssueDraft {
        self.on_always_ask = Some(Rc::new(on));
        self
    }
}

/// What the card keeps: whether its form is open, a save sent, all of a long body shown, and the form's words.
#[derive(Clone, Default)]
struct Kept {
    editing: bool,
    sent: bool,
    all: bool,
    missing: bool,
    round: usize,
    title: SharedString,
    body: SharedString,
    labels: SharedString,
    memory: Option<SharedString>,
    /// Come back to as it was left: it takes no focus from where the person is.
    left: bool,
}

/// The form's words, half written.
type Half = [SharedString; 3];

impl Kept {
    /// As it was left, where its form was open.
    fn left(memory: Option<&SharedString>) -> Kept {
        let kept = Kept {
            memory: memory.cloned(),
            ..Kept::default()
        };
        match half_written::<Half>(memory) {
            None => kept,
            Some([title, body, labels]) => Kept {
                editing: true,
                left: true,
                title,
                body,
                labels,
                ..kept
            },
        }
    }

    fn keep(&self) {
        let now = || [self.title.clone(), self.body.clone(), self.labels.clone()];
        keep_half_written::<Half>(self.memory.as_ref(), self.editing.then(now));
    }
}

fn named(id: &ElementId, what: impl Into<SharedString>) -> ElementId {
    (id.clone(), what.into()).into()
}

fn parse_labels(line: &str) -> Vec<SharedString> {
    line.split(',')
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(|label| SharedString::from(label.to_owned()))
        .collect()
}

impl RenderOnce for IssueDraft {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let folds = matches!(
            self.props.state,
            IssueDraftState::Filed | IssueDraftState::Discarded
        );
        let id = self.id.clone();
        // Pressed here: the button that had focus goes with the card.
        let pressed = window.use_keyed_state(named(&id, "pressed"), cx, |_, _| false);
        let was = window.use_keyed_state(named(&id, "was"), cx, |window, cx| {
            (
                !folds,
                althar_kit::control::focus_handle(&named(&id, "line"), window, cx),
            )
        });
        let (was_open, focus) = was.read(cx).clone();
        if was_open && folds && (*pressed.read(cx) || window.focused(cx).is_none()) {
            let focus = focus.clone();
            after_frame(window, cx, move |window, cx| {
                focus_quietly(&focus, None, window, cx)
            });
        }
        if was_open == folds {
            was.update(cx, |was, _| was.0 = !folds);
        }
        match self.props.state {
            IssueDraftState::Filed | IssueDraftState::Discarded => self.line(focus),
            _ => self.card(pressed, window, cx),
        }
    }
}

impl IssueDraft {
    /// Filed or discarded: one line.
    fn line(self, focus: gpui_kit::FocusHandle) -> gpui_kit::AnyElement {
        let text = &words().kit.coordinator.issue_draft;
        let id = self.id;
        let props = self.props;
        let mark = el(&STYLES, "lineMark")
            .tag("svg")
            .styling(BrandMark::new(props.mark).size(12.));
        let filed = props.state == IssueDraftState::Filed;
        let key = props
            .issue
            .as_ref()
            .map(|issue| match safe_href(Some(&issue.href)) {
                Some(url) => el(&STYLES, "key")
                    .tag("a")
                    .attr("href", url.clone())
                    .attr("target", "_blank")
                    .on(div()
                        .id(named(&id, "key"))
                        .role(Role::Link)
                        .tab_index(0)
                        .aria_label(format!("{} {}", issue.key, text.new_tab))
                        .on_click(move |_, _, cx| althar_kit::links::open(&url, cx)))
                    .observed()
                    .text(issue.key.clone()),
                None => el(&STYLES, "key").tag("span").text(issue.key.clone()),
            });
        let line = el(&STYLES, "line")
            .tag("article")
            .when(filed && !props.left_off.is_empty(), |line| {
                line.class(&STYLES, "lineWraps")
            })
            .attr("data-rhythm", Rhythm::Fold.name())
            .on(div().id(id.clone()).role(Role::Article).track_focus(&focus))
            .observed()
            .child(mark);
        if !filed {
            return line
                .child(el(&STYLES, "said").tag("span").text(text.discarded))
                .child(
                    el(&STYLES, "lineTitle struck")
                        .tag("span")
                        .text(props.title),
                )
                .into_any_element();
        }
        let key = key.unwrap_or_else(|| el(&STYLES, "key").tag("span"));
        let said = text.filed(&props.source, key).into_iter().fold(
            el(&STYLES, "said").tag("span"),
            |said, part| match part {
                Part::Words(words) => said.text(words.into_owned()),
                Part::Item(item) => said.child(item),
            },
        );
        line.child(said)
            .child(el(&STYLES, "lineTitle").tag("span").text(props.title))
            .when_some(self.on_always_ask.filter(|_| props.direct), |line, on| {
                line.element(
                    LinkButton::new(named(&id, "ask"), text.always_ask)
                        .class(&STYLES, "lineAsk")
                        .on_click(move |_, window, cx| on(window, cx)),
                )
            })
            .when(!props.left_off.is_empty(), |line| {
                let off: Vec<&str> = props.left_off.iter().map(SharedString::as_ref).collect();
                line.child(el(&STYLES, "leftOff").tag("span").text(format!(
                    "{} {}",
                    text.left_off,
                    off.join(" ")
                )))
            })
            .into_any_element()
    }

    fn card(
        self,
        pressed: Entity<bool>,
        window: &mut Window,
        cx: &mut App,
    ) -> gpui_kit::AnyElement {
        let text = &words().kit.coordinator.issue_draft;
        let id = self.id.clone();
        let props = self.props.clone();
        let state = props.state;
        let kept = window.use_keyed_state(named(&id, "kept"), cx, |_, _| {
            Kept::left(props.memory.as_ref())
        });
        if kept.read(cx).sent && !props.saving {
            kept.update(cx, |kept, _| {
                kept.sent = false;
                kept.editing = props.refused;
            });
        }
        let now = kept.read(cx).clone();
        now.keep();
        let waiting = state == IssueDraftState::Waiting;
        let filing = state == IssueDraftState::Filing;
        let busy = waiting || filing;
        let failed = state == IssueDraftState::Failed;
        let unsure = state == IssueDraftState::Uncertain;
        let open = now.editing && !busy && self.on_change.is_some();
        let edit = althar_kit::control::focus_handle(&named(&id, "edit"), window, cx);
        // The form put away, focus goes back to Edit: what had it went with the form.
        let was_open = window.use_keyed_state(named(&id, "was-open"), cx, |_, _| open);
        if was_open.update(cx, |was, _| std::mem::replace(was, open)) && !open {
            let edit = edit.clone();
            after_frame(window, cx, move |window, cx| {
                focus_quietly(&edit, None, window, cx)
            });
        }
        let long = props.body.encode_utf16().count() > LONG_CHARS
            || props.body.split('\n').count() > LONG_LINES;
        let kicker = text.kicker(&props.source, &props.container);
        let head = el(&STYLES, "head")
            .child(
                el(&STYLES, "kicker")
                    .tag("span")
                    .child(
                        el(&STYLES, "mark")
                            .tag("svg")
                            .styling(BrandMark::new(props.mark).size(11.)),
                    )
                    .text(kicker.clone()),
            )
            .when(!open, |head| {
                head.child(el(&STYLES, "title").styling(Heading::new(
                    named(&id, "title"),
                    HeadingLevel::H3,
                    props.title.clone(),
                )))
            });
        let label: SharedString = if open {
            kicker.clone().into()
        } else {
            format!("{kicker} {}", props.title).into()
        };
        let card = el(&STYLES, "card")
            .tag("article")
            .attr("data-rhythm", Rhythm::Card.name())
            .on(div().id(id.clone()).role(Role::Article).aria_label(label))
            .observed()
            .child(head);
        if open {
            let (form, save) = self.form(kept, window, cx);
            // Enter in a line of it saves, as it submits a form.
            return Provide::new(Rc::new(Form::new(save)), card.child(form)).into_any_element();
        }
        let body = (!props.body.is_empty()).then(|| {
            let toggle = kept.clone();
            el(&STYLES, "bodyWrap")
                .child(
                    el(&STYLES, "body")
                        .when(long && !now.all, |body| body.class(&STYLES, "clamped"))
                        .child(el(&STYLES, "plain").tag("p").text(props.body.clone())),
                )
                .when(long, |wrap| {
                    wrap.inline(
                        LinkButton::new(
                            named(&id, "more"),
                            if now.all {
                                text.show_less
                            } else {
                                text.show_all
                            },
                        )
                        .class(&STYLES, "more")
                        .expanded(now.all)
                        .on_click(move |_, window, cx| {
                            toggle.update(cx, |kept, _| kept.all = !kept.all);
                            window.refresh();
                        }),
                    )
                })
        });
        let mut quiet: Vec<String> = Vec::new();
        if let Some(priority) = &props.priority {
            quiet.push(text.prioritised(priority));
        }
        quiet.extend(props.details.iter().map(ToString::to_string));
        if !props.labels.is_empty() {
            let labels: Vec<&str> = props.labels.iter().map(SharedString::as_ref).collect();
            quiet.push(text.labelled(&labels));
        }
        let with_error = |said: String| match &props.error {
            Some(error) => format!("{said} {error}"),
            None => said,
        };
        let has_foot = busy
            || self.on_always_at_once.is_some()
            || self.on_discard.is_some()
            || self.on_change.is_some()
            || self.on_file.is_some();
        let foot = has_foot.then(|| {
            let mut note = (el(&STYLES, "note").tag("span")).live(named(&id, "note"));
            if filing {
                note = note.text(text.filing(&props.source));
            } else if waiting {
                note = note.text(match &props.waiting_until {
                    Some(until) => text.waiting_until(&props.source, until),
                    None => text.waiting(&props.source),
                });
            } else if let Some(on) = self
                .on_always_at_once
                .clone()
                .filter(|_| state == IssueDraftState::Pending)
            {
                note = note.inline(
                    LinkButton::new(named(&id, "always"), text.always_at_once)
                        .on_click(move |_, window, cx| on(window, cx)),
                );
            }
            let mut foot = el(&STYLES, "foot").child(note);
            if let Some(on) = self.on_discard.clone().filter(|_| !filing) {
                let pressed = pressed.clone();
                foot = foot.element(
                    Button::new(named(&id, "discard"), text.discard)
                        .variant(ButtonVariant::Quiet)
                        .on_click(move |_, window, cx| {
                            pressed.update(cx, |pressed, _| *pressed = true);
                            on(window, cx)
                        }),
                );
            }
            if self.on_change.is_some() && !busy {
                let (kept, props) = (kept.clone(), props.clone());
                foot = foot.element(
                    Button::new(named(&id, "edit"), text.edit)
                        .track_focus(&edit)
                        .on_click(move |_, window, cx| {
                            kept.update(cx, |kept, _| {
                                kept.editing = true;
                                kept.left = false;
                                kept.round += 1;
                                kept.missing = false;
                                kept.title = props.title.clone();
                                kept.body = props.body.clone();
                                kept.labels = props
                                    .labels
                                    .iter()
                                    .map(SharedString::as_ref)
                                    .collect::<Vec<_>>()
                                    .join(", ")
                                    .into();
                            });
                            window.refresh();
                        }),
                );
            }
            if let Some(on) = self.on_file.clone() {
                let pressed = pressed.clone();
                foot = foot.element(
                    Button::new(
                        named(&id, "file"),
                        if failed || unsure {
                            text.file_again
                        } else {
                            text.file
                        },
                    )
                    .variant(ButtonVariant::Signal)
                    .busy(busy)
                    .on_click(move |_, window, cx| {
                        pressed.update(cx, |pressed, _| *pressed = true);
                        on(window, cx)
                    }),
                );
            }
            foot
        });
        card.when_some(body, |card, body| card.child(body))
            .when(!quiet.is_empty(), |card| {
                card.child(el(&STYLES, "labels").tag("p").text(quiet.join(" · ")))
            })
            .when(failed, |card| {
                card.child(
                    el(&STYLES, "problem").styling(
                        Problem::new(named(&id, "failed"), with_error(text.failed(&props.source)))
                            .size(ProblemSize::Small),
                    ),
                )
            })
            .child(El::new().live(named(&id, "came")).when(unsure, |live| {
                live.child(
                    el(&STYLES, "unsure")
                        .tag("p")
                        .text(with_error(text.uncertain(&props.source))),
                )
            }))
            .when_some(foot, |card, foot| card.child(foot))
            .into_any_element()
    }

    /// The form that edits it, in its card's place.
    fn form(self, kept: Entity<Kept>, window: &mut Window, cx: &mut App) -> (El, Then) {
        let text = &words().kit.coordinator.issue_draft;
        let id = self.id;
        let now = kept.read(cx).clone();
        let round = now.round;
        let field = |what: &str| named(&id, format!("{what}-{round}"));
        // The title takes focus as the form opens.
        let focus =
            window.use_keyed_state(field("focus"), cx, |_, _| Rc::new(Cell::new(!now.left)));
        let focus = focus.read(cx).clone();
        let cancel: Then = {
            let kept = kept.clone();
            Rc::new(move |window, cx| {
                kept.update(cx, |kept, _| {
                    kept.editing = false;
                    kept.sent = false;
                });
                window.refresh();
            })
        };
        let save: Then = {
            let (kept, on, focus) = (kept.clone(), self.on_change.clone(), focus.clone());
            Rc::new(move |window, cx| {
                let now = kept.read(cx).clone();
                let title: SharedString = now.title.trim().to_owned().into();
                if title.is_empty() {
                    kept.update(cx, |kept, _| kept.missing = true);
                    focus.set(true);
                    window.refresh();
                    return;
                }
                if let Some(on) = &on {
                    on(
                        &IssueDraftEdit {
                            title,
                            body: now.body.clone(),
                            labels: parse_labels(&now.labels),
                        },
                        window,
                        cx,
                    );
                }
                kept.update(cx, |kept, _| kept.sent = true);
                window.refresh();
            })
        };
        let row = |words: &'static str| {
            el(&STYLES, "row").child(el(&STYLES, "label").tag("label").text(words))
        };
        let typing = kept.clone();
        let title_save = save.clone();
        let mut title = row(text.title_label).element(
            Field::new(field("title"))
                .default_value(now.title.to_string())
                .aria_label(text.title_label)
                .invalid(now.missing)
                .description(if now.missing { text.title_missing } else { "" })
                .focus_when(focus)
                .on_secondary_enter(move |window, cx| title_save(window, cx))
                .on_change(move |value, window, cx| {
                    typing.update(cx, |kept, _| {
                        kept.title = value.clone();
                        if !value.trim().is_empty() {
                            kept.missing = false;
                        }
                    });
                    window.refresh();
                }),
        );
        if now.missing {
            title = title.element(FieldError::new(named(&id, "missing"), text.title_missing));
        }
        let typing = kept.clone();
        let body = row(text.body_label).element(
            Field::area(field("body"))
                .rows(6)
                .default_value(now.body.to_string())
                .aria_label(text.body_label)
                .on_change(move |value, _, cx| {
                    typing.update(cx, |kept, _| {
                        kept.body = value.clone();
                        kept.keep();
                    })
                }),
        );
        let typing = kept.clone();
        let labels = row(text.labels_label)
            .element(
                Field::new(field("labels"))
                    .default_value(now.labels.to_string())
                    .aria_label(text.labels_label)
                    .description(text.labels_hint)
                    .on_change(move |value, _, cx| {
                        typing.update(cx, |kept, _| {
                            kept.labels = value.clone();
                            kept.keep();
                        })
                    }),
            )
            .child(el(&STYLES, "hint").tag("span").text(text.labels_hint));
        let fields = el(&STYLES, "fields").child(title).child(body).child(labels);
        let (discard, press_save) = (cancel.clone(), save.clone());
        let foot = el(&STYLES, "foot")
            .child(el(&STYLES, "note").tag("span"))
            .element(
                Button::new(named(&id, "cancel"), text.cancel)
                    .variant(ButtonVariant::Quiet)
                    .on_click(move |_, window, cx| discard(window, cx)),
            )
            .element(
                Button::new(named(&id, "save"), text.save)
                    .submit(true)
                    .busy(self.props.saving)
                    .on_click(move |_, window, cx| press_save(window, cx)),
            );
        let form = El::new()
            .maybe_class(&STYLES, "form")
            .tag("form")
            .on(div()
                .id(named(&id, "form"))
                .role(Role::Form)
                .aria_label(text.editing)
                // its Escape, not a panel's round it
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key != "escape" {
                        return;
                    }
                    cx.stop_propagation();
                    cancel(window, cx);
                }))
            .observed()
            .child(fields)
            .child(foot);
        (form, save)
    }
}

#[cfg(test)]
mod tests {
    use althar_kit::harness;
    use gpui_kit::{IntoElement as _, VisualTestContext};
    use serde_json::json;

    use super::*;

    /// Half reworded, it is in its form as the card is drawn again: scrolled far from, the card isn't drawn.
    #[test]
    fn being_reworded_it_is_in_its_form_until_it_is_put_away() {
        let text = &words().kit.coordinator.issue_draft;
        let shown = Rc::new(Cell::new(true));
        let shows = shown.clone();
        let mut app = harness::app();
        let cx = harness::open(&mut app, move |_, _| {
            if !shows.get() {
                return div().into_any_element();
            }
            let props: IssueDraftProps = serde_json::from_value(json!({
                "mark": "linear", "source": "Linear", "container": "Kestrel", "title": "Retry",
                "body": "Once.", "labels": [], "state": "pending", "memory": "issue:1",
            }))
            .expect("the draft reads");
            IssueDraft::new("issue", props)
                .on_change(|_, _, _| {})
                .into_any_element()
        });
        let press = |name: &str, cx: &mut VisualTestContext| {
            let at = harness::middle(&harness::node(cx, Role::Button, name));
            harness::click(at, cx);
            harness::frame(cx);
        };
        let body = |cx: &mut VisualTestContext| {
            let node = harness::node(cx, Role::MultilineTextInput, text.body_label);
            node.node.value().map(str::to_owned)
        };
        let away_and_back = |cx: &mut VisualTestContext| {
            for show in [false, true] {
                shown.set(show);
                harness::frame(cx);
            }
        };
        press(text.edit, cx);
        let field = harness::node(cx, Role::MultilineTextInput, text.body_label);
        harness::click(harness::middle(&field), cx);
        cx.simulate_input(" Twice.");
        harness::frame(cx);
        let was = body(cx);
        assert_ne!(was.as_deref(), Some("Once."));
        away_and_back(cx);
        assert_eq!(body(cx), was);
        press(text.cancel, cx);
        away_and_back(cx);
        let form = |cx: &mut VisualTestContext| {
            let mut nodes = harness::nodes(cx).into_iter();
            nodes.any(|node| node.node.role() == Role::Form)
        };
        assert!(!form(cx));
    }
}
