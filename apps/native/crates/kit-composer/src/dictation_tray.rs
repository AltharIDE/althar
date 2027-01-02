//! `composer/DictationTray`: what stands between the microphone and dictating, in a tray joined to the composer's
//! top: the offer to download a speech model the first time, the download as it comes down (the tray's bottom edge is
//! its bar), and what is in the way when something is.
//!
//! When the tray turns to a state that asks something, its first action takes focus, unless something else (a field
//! you are typing in, or any control that is a tab stop) has it; but from what it sits on, as the composer's
//! microphone, which the composer gives it ([`TrayHost`], the web's `data-tray-host`), it takes it. Each state's
//! headline is a polite status, announced once; the sizes and times beside it are not. The headline is the web's
//! `<output>`, inline in its paragraph: its words and the facts after them are one line of text, and its host a
//! node over its words, with no name of its own.
//!
//! The web's `<progress>` is a bar the CSS engine doesn't draw (`::-webkit-progress-value`): its value is a child
//! here, 1.5 px high along the tray's bottom edge in the module's colours (`--live`, or `--t-3` once stopped), and
//! its role, name and value are the element's.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    control::focus_handle,
    css::{El, Module, el},
    foundations::{DictationSetup, Icon, IconName, device::device},
    observe::Observe as _,
    primitives::provide::provided,
    primitives::{Button, ButtonSize, IconButton, IconButtonSize, LinkButton},
};
use althar_words::{types::DictationTrayText, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, KeyDownEvent, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("composer/DictationTray/DictationTray.module.css");

/// Where dictation stands before it can listen, with what each state needs to say. Sizes and times arrive formatted.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DictationState {
    Offer {
        size: String,
    },
    Asking,
    Downloading {
        got: String,
        size: String,
        left: Option<String>,
        progress: f64,
    },
    Preparing,
    Stopped {
        got: String,
        size: String,
        progress: f64,
    },
    /// `need`: what the model still needs; `free`: what the disk has.
    NoRoom {
        need: String,
        free: String,
    },
    Denied,
    NoMicrophone,
    /// `said`: how long the kept recording is, when there is one.
    Failed {
        said: Option<String>,
    },
}

impl DictationState {
    pub fn kind(&self) -> DictationSetup {
        match self {
            DictationState::Offer { .. } => DictationSetup::Offer,
            DictationState::Asking => DictationSetup::Asking,
            DictationState::Downloading { .. } => DictationSetup::Downloading,
            DictationState::Preparing => DictationSetup::Preparing,
            DictationState::Stopped { .. } => DictationSetup::Stopped,
            DictationState::NoRoom { .. } => DictationSetup::NoRoom,
            DictationState::Denied => DictationSetup::Denied,
            DictationState::NoMicrophone => DictationSetup::NoMicrophone,
            DictationState::Failed { .. } => DictationSetup::Failed,
        }
    }
}

/// What a tray sits on, given to it by its host (the composer): the parts focus is taken from as the tray asks.
pub struct TrayHost {
    pub near: Vec<gpui_kit::FocusHandle>,
}

/// The states that ask you something: their first action takes focus when the tray turns to them.
fn asks(kind: DictationSetup) -> bool {
    matches!(
        kind,
        DictationSetup::Offer
            | DictationSetup::Stopped
            | DictationSetup::Denied
            | DictationSetup::NoMicrophone
            | DictationSetup::Failed
    )
}

/// What a story's JSON gives a tray, beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationTrayProps {
    pub state: DictationState,
}

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// The tray ([module docs](self)).
#[derive(IntoElement)]
pub struct DictationTray {
    id: ElementId,
    state: DictationState,
    text: Option<DictationTrayText>,
    on_download: Option<Handler>,
    on_cancel: Option<Handler>,
    on_retry: Option<Handler>,
    on_open_settings: Option<Handler>,
    on_discard: Option<Handler>,
    on_dismiss: Option<Handler>,
    class: Option<(&'static Module, &'static str)>,
}

impl DictationTray {
    pub fn new(id: impl Into<ElementId>, state: DictationState) -> DictationTray {
        DictationTray {
            id: id.into(),
            state,
            text: None,
            on_download: None,
            on_cancel: None,
            on_retry: None,
            on_open_settings: None,
            on_discard: None,
            on_dismiss: None,
            class: None,
        }
    }

    /// A class of the screen's own on the tray, as a consumer's `className`: how it is drawn where no composer carries it.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> DictationTray {
        self.class = Some((module, class));
        self
    }

    pub fn props(mut self, props: DictationTrayProps) -> DictationTray {
        self.state = props.state;
        self
    }

    /// Where dictation stands, over what it was made with.
    pub fn state(mut self, state: DictationState) -> DictationTray {
        self.state = state;
        self
    }

    /// What it says, in place of the kit's own words, which are the Mac's.
    pub fn text(mut self, text: DictationTrayText) -> DictationTray {
        self.text = Some(text);
        self
    }

    /// Yes to the offer: the consumer asks for the microphone, then downloads.
    pub fn on_download(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> DictationTray {
        self.on_download = Some(Rc::new(on));
        self
    }

    /// Stops the download and keeps nothing of it.
    pub fn on_cancel(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> DictationTray {
        self.on_cancel = Some(Rc::new(on));
        self
    }

    /// Carries on a stopped download (or one there wasn't room for), or writes down a kept recording again.
    pub fn on_retry(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> DictationTray {
        self.on_retry = Some(Rc::new(on));
        self
    }

    /// Opens the system's settings for the microphone (denied) or for sound (no microphone).
    pub fn on_open_settings(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> DictationTray {
        self.on_open_settings = Some(Rc::new(on));
        self
    }

    /// Throws away a recording that couldn't be written down.
    pub fn on_discard(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> DictationTray {
        self.on_discard = Some(Rc::new(on));
        self
    }

    /// Closes the tray: not now, or hide while the download carries on. Escape too.
    pub fn on_dismiss(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> DictationTray {
        self.on_dismiss = Some(Rc::new(on));
        self
    }
}

/// What a state shows.
#[derive(Default)]
struct View {
    head: String,
    facts: Option<String>,
    note: Option<String>,
    problem: bool,
    /// The download's share, from 0 to 1, where there is a bar.
    bar: Option<f64>,
    stopped: bool,
    actions: Vec<AnyElement>,
}

impl RenderOnce for DictationTray {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = (self.text.clone())
            .unwrap_or_else(|| words().kit.composer.dictation_tray(device().this));
        let id = self.id.clone();
        let kind = self.state.kind();
        let first = focus_handle(&(id.clone(), "first").into(), window, cx);

        // When the tray turns to something that asks, its first action takes focus, unless something has it; but from
        // what it sits on it takes it.
        let near = provided::<TrayHost>();
        let seen = window.use_keyed_state((id.clone(), "kind"), cx, |_, _| None::<DictationSetup>);
        if *seen.read(cx) != Some(kind) {
            seen.update(cx, |seen, _| *seen = Some(kind));
            if asks(kind) {
                let first = first.clone();
                window.on_next_frame(move |window, cx| {
                    let from_host = near.as_ref().is_some_and(|near| {
                        near.near.iter().any(|handle| handle.is_focused(window))
                    });
                    if from_host || window.focused(cx).is_none_or(|focused| !focused.tab_stop) {
                        first.focus(window, cx);
                    }
                });
            }
        }

        let close = |label: &str| {
            self.on_dismiss.clone().map(|on| {
                IconButton::new((id.clone(), "close"), IconName::Close, label.to_string())
                    .size(IconButtonSize::Small)
                    .on_click(move |_, window, cx| on(window, cx))
                    .into_any_element()
            })
        };
        let primary = |on: &Option<Handler>, name: &str, label: &str| {
            on.clone().map(|on| {
                Button::new((id.clone(), name.to_string()), label.to_string())
                    .size(ButtonSize::Small)
                    .track_focus(&first)
                    .on_click(move |_, window, cx| on(window, cx))
                    .into_any_element()
            })
        };
        let link = |on: &Option<Handler>, name: &str, label: &str| {
            on.clone().map(|on| {
                LinkButton::new((id.clone(), name.to_string()), label.to_string())
                    .on_click(move |_, window, cx| on(window, cx))
                    .into_any_element()
            })
        };
        let actions = |parts: Vec<Option<AnyElement>>| parts.into_iter().flatten().collect();

        let view = match &self.state {
            DictationState::Offer { size } => View {
                head: t.offer.clone(),
                facts: Some(t.offer_facts(size)),
                note: Some(t.offer_note.clone()),
                actions: actions(vec![
                    primary(&self.on_download, "download", &t.download),
                    close(&t.not_now),
                ]),
                ..View::default()
            },
            DictationState::Asking => View {
                head: t.asking.clone(),
                note: t.asking_note.clone(),
                actions: actions(vec![close(&t.close)]),
                ..View::default()
            },
            DictationState::Downloading {
                got,
                size,
                left,
                progress,
            } => View {
                head: t.downloading.clone(),
                facts: Some(t.downloading_facts(got, size, left.as_deref())),
                bar: Some(*progress),
                actions: actions(vec![
                    link(&self.on_cancel, "cancel", &t.cancel),
                    close(&t.hide),
                ]),
                ..View::default()
            },
            DictationState::Preparing => View {
                head: t.preparing.clone(),
                bar: Some(1.),
                actions: actions(vec![close(&t.hide)]),
                ..View::default()
            },
            DictationState::Stopped {
                got,
                size,
                progress,
            } => View {
                head: t.stopped.clone(),
                problem: true,
                note: Some(t.stopped_note(got, size)),
                bar: Some(*progress),
                stopped: true,
                actions: actions(vec![
                    primary(&self.on_retry, "retry", &t.retry),
                    link(&self.on_cancel, "cancel", &t.cancel),
                ]),
                ..View::default()
            },
            DictationState::NoRoom { need, free } => View {
                head: t.no_room.clone(),
                problem: true,
                note: Some(t.no_room_note(need, free)),
                actions: actions(vec![
                    primary(&self.on_retry, "retry", &t.retry),
                    link(&self.on_cancel, "cancel", &t.cancel),
                ]),
                ..View::default()
            },
            DictationState::Denied => View {
                head: t.denied.clone(),
                problem: true,
                note: Some(t.denied_note.clone()),
                actions: actions(vec![
                    primary(&self.on_open_settings, "settings", &t.open_privacy),
                    close(&t.close),
                ]),
                ..View::default()
            },
            DictationState::NoMicrophone => View {
                head: t.no_microphone.clone(),
                problem: true,
                note: Some(t.no_microphone_note.clone()),
                actions: actions(vec![
                    primary(&self.on_open_settings, "settings", &t.open_sound),
                    close(&t.close),
                ]),
                ..View::default()
            },
            DictationState::Failed { said } => View {
                head: t.failed.clone(),
                problem: true,
                note: Some(t.failed_note(said.as_deref())),
                actions: actions(vec![
                    primary(&self.on_retry, "retry", &t.retry),
                    link(&self.on_discard, "discard", &t.discard),
                ]),
                ..View::default()
            },
        };

        let escape = self.on_dismiss.clone();
        let facts = view.facts.filter(|facts| !facts.is_empty());
        let mut root = el(&STYLES, "tray").tag("div");
        if let Some((module, class)) = self.class {
            root = root.class(module, class);
        }
        root.on(div()
            .id(id.clone())
            .role(Role::Group)
            .aria_label(SharedString::from(t.label.clone()))
            .key_context("DictationTray")
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let Some(dismiss) = escape.as_ref() else {
                    return;
                };
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    dismiss(window, cx);
                }
            }))
        // What its `rise` is kept by, from frame to frame.
        .id(id.clone())
        .observed()
        .child(
            el(&STYLES, if view.problem { "main problem" } else { "main" })
                .child(
                    el(&STYLES, "icon").tag("svg").styling(
                        Icon::new(if view.problem {
                            IconName::Problem
                        } else {
                            IconName::Mic
                        })
                        .size(14.),
                    ),
                )
                .child(
                    el(&STYLES, "words")
                        .child(
                            el(&STYLES, "head")
                                .tag("p")
                                // `<output>`: inline, its words in the headline's own line, with the
                                // facts after them; a live region with no name of its own.
                                .child(
                                    el(&STYLES, "live")
                                        .tag("output")
                                        .on(div()
                                            .id((id.clone(), "status"))
                                            .role(Role::Status)
                                            .aria_label(SharedString::default()))
                                        .finish(|host| {
                                            host.aria(Aria {
                                                live: Some(Live::Polite),
                                                ..Aria::default()
                                            })
                                            .observe()
                                            .into_any_element()
                                        })
                                        .text(view.head),
                                )
                                .when_some(facts, |head, facts| {
                                    head.child(
                                        el(&STYLES, "facts")
                                            .tag("span")
                                            .text(format!(" · {facts}")),
                                    )
                                }),
                        )
                        .when_some(view.note.filter(|note| !note.is_empty()), |words, note| {
                            words.child(el(&STYLES, "note").tag("p").text(note))
                        }),
                ),
        )
        .child(
            view.actions
                .into_iter()
                .fold(el(&STYLES, "actions"), |actions, action| {
                    actions.element(action)
                }),
        )
        .when_some(view.bar, |tray, share| {
            tray.child(bar(&id, &t.progress, share, view.stopped))
        })
    }
}

/// The download's bar: a `<progress max=100>`, whose value is drawn as a child of it.
fn bar(id: &ElementId, label: &str, share: f64, stopped: bool) -> El {
    let value = (share.clamp(0., 1.) * 100.).round();
    el(&STYLES, if stopped { "bar barStopped" } else { "bar" })
        .tag("progress")
        // `width: calc(100% + 2px)` isn't resolved for an absolutely placed box here: `left` and `right` say the same.
        .style("width", "auto")
        .style("right", "-1px")
        .on(div()
            .id((id.clone(), "bar"))
            .role(Role::ProgressIndicator)
            .aria_label(SharedString::from(label.to_string()))
            .aria_numeric_value(value)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.))
        .observed()
        .child(
            El::new()
                .style("width", format!("{value}%"))
                .style("height", "100%")
                .style(
                    "background",
                    if stopped { "var(--t-3)" } else { "var(--live)" },
                ),
        )
}

#[cfg(test)]
mod tests {
    //! The web has no test file for it: the stories' plays are the assertions (Focus And Escape, Keeps Typing), and
    //! what each state says and offers.

    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{IntoElement, accesskit::Role};

    use super::*;
    use crate::harness::{app, keys, lines, open, with_role};

    fn offer() -> DictationState {
        DictationState::Offer {
            size: "480 MB".into(),
        }
    }

    fn named(role: Role, cx: &mut gpui_kit::VisualTestContext) -> Vec<String> {
        with_role(role, cx)
            .iter()
            .map(|node| node.node.label().unwrap_or_default().to_string())
            .collect()
    }

    #[test]
    fn the_offer_says_what_it_needs_and_its_size_and_gives_download_then_not_now() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            DictationTray::new("tray", offer())
                .on_download(|_, _| {})
                .on_dismiss(|_, _| {})
                .into_any_element()
        });
        assert_eq!(named(Role::Group, cx), ["Dictation"]);
        assert_eq!(named(Role::Button, cx), ["Download", "Not now"]);
        let painted = lines(cx).join("|");
        assert!(
            painted.contains("Dictation needs a speech model on this"),
            "{painted}"
        );
        assert!(painted.contains("480 MB"), "{painted}");
    }

    #[test]
    fn the_headline_and_its_facts_are_one_line_of_text() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            DictationTray::new("tray", offer()).into_any_element()
        });
        let t = words().kit.composer.dictation_tray(device().this);
        let line = format!("{} · {}", t.offer, t.offer_facts("480 MB"));
        assert!(lines(cx).contains(&line), "{:?}", lines(cx));
        // The status is the headline alone, and what names it is nothing: it is read as it changes.
        assert_eq!(named(Role::Status, cx), [String::new()]);
    }

    /// `FocusAndEscape`: shown with nothing focused, the first action takes focus, so Escape closes the tray.
    #[test]
    fn shown_with_nothing_focused_its_first_action_takes_focus() {
        let mut app = app();
        let closed = Rc::new(Cell::new(0));
        let cx = open(&mut app, {
            let closed = closed.clone();
            move |_, _| {
                let closed = closed.clone();
                DictationTray::new("tray", offer())
                    .on_download(|_, _| {})
                    .on_dismiss(move |_, _| closed.set(closed.get() + 1))
                    .into_any_element()
            }
        });
        crate::harness::frame(cx);
        crate::harness::frame(cx);
        keys("escape", cx);
        assert_eq!(closed.get(), 1);
    }

    #[test]
    fn without_callbacks_there_is_nothing_to_press() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            DictationTray::new(
                "tray",
                DictationState::Downloading {
                    got: "198 MB".into(),
                    size: "480 MB".into(),
                    left: Some("about 20 s".into()),
                    progress: 0.4125,
                },
            )
            .into_any_element()
        });
        assert!(named(Role::Button, cx).is_empty());
        let bars = with_role(Role::ProgressIndicator, cx);
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].node.numeric_value(), Some(41.));
    }

    #[test]
    fn what_is_in_the_way_reads_as_a_problem_with_its_actions() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            DictationTray::new(
                "tray",
                DictationState::Stopped {
                    got: "291 MB".into(),
                    size: "480 MB".into(),
                    progress: 291. / 480.,
                },
            )
            .on_retry(|_, _| {})
            .on_cancel(|_, _| {})
            .into_any_element()
        });
        assert_eq!(named(Role::Button, cx), ["Try again", "Cancel"]);
        assert_eq!(
            with_role(Role::ProgressIndicator, cx)[0]
                .node
                .numeric_value(),
            Some(61.)
        );
        assert_eq!(named(Role::Status, cx), [""; 1].map(String::from));
    }

    #[test]
    fn it_has_a_bar_only_while_it_downloads_or_prepares() {
        for (state, bars) in [
            (offer(), 0),
            (DictationState::Asking, 0),
            (DictationState::Preparing, 1),
            (DictationState::Denied, 0),
        ] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                DictationTray::new("tray", state.clone()).into_any_element()
            });
            assert_eq!(with_role(Role::ProgressIndicator, cx).len(), bars);
        }
    }

    #[test]
    fn escape_closes_the_tray_from_inside_it() {
        let mut app = app();
        let closed = Rc::new(Cell::new(0));
        let cx = open(&mut app, {
            let closed = closed.clone();
            move |_, _| {
                let closed = closed.clone();
                DictationTray::new("tray", offer())
                    .on_download(|_, _| {})
                    .on_dismiss(move |_, _| closed.set(closed.get() + 1))
                    .into_any_element()
            }
        });
        let download = with_role(Role::Button, cx)
            .into_iter()
            .find(|node| node.node.label() == Some("Download"))
            .expect("Download");
        crate::harness::click(download.bounds.center(), cx);
        assert_eq!(closed.get(), 0);
        keys("escape", cx);
        assert_eq!(closed.get(), 1);
    }

    #[test]
    fn something_else_having_focus_keeps_it() {
        let mut app = app();
        let field = Rc::new(std::cell::RefCell::new(None));
        let cx = open(&mut app, {
            let field = field.clone();
            move |window, cx| {
                let handle = focus_handle(&"field".into(), window, cx).tab_stop(true);
                if !handle.is_focused(window) && field.borrow().is_none() {
                    handle.focus(window, cx);
                }
                field.replace(Some(handle));
                DictationTray::new("tray", offer())
                    .on_download(|_, _| {})
                    .into_any_element()
            }
        });
        crate::harness::frame(cx);
        crate::harness::frame(cx);
        let field = field.borrow().clone().unwrap();
        assert!(cx.update(|window, _| field.is_focused(window)));
    }
}
