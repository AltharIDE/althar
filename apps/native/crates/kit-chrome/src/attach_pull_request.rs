//! `chrome/AttachPullRequest`: attaching a task to an open pull request it didn't open: one opened by hand, or
//! upstream from the fork its work goes to. The person gives its link or number; from then on the task follows it, and
//! its work goes to that pull request's branch, with no new one. Where the task's branch isn't based on that pull
//! request's head, a second page says what starting from the head keeps, and nothing changes until it is pressed. One
//! the runtime refuses says why under the link, which stays to be changed and sent again; the words go as soon as it
//! is.

use std::rc::Rc;

use althar_kit::primitives::{
    Button, ButtonVariant, Dialog, Field, FieldError, Problem,
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div, px,
};
use serde::Deserialize;

use crate::sheet::{Then, bulleted};

/// `width={460}`.
const WIDTH: f32 = 460.;

/// Where the task's branch isn't based on the pull request's head: its name, its branch, and how many commits of its
/// own starting there keeps.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StartFrom {
    pub name: SharedString,
    pub source: SharedString,
    pub own: u32,
}

/// What a story's JSON gives it, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AttachPullRequestProps {
    pub start: Option<StartFrom>,
    /// What the person typed, kept while they look at starting from its head.
    pub default_value: SharedString,
    pub busy: bool,
    pub error: Option<SharedString>,
}

type OnAttach = Rc<dyn Fn(&str, bool, &mut Window, &mut App)>;

/// `AttachPullRequest::new("attach", props).on_attach(…).on_close(…)`.
#[derive(IntoElement)]
pub struct AttachPullRequest {
    id: ElementId,
    props: AttachPullRequestProps,
    on_attach: Option<OnAttach>,
    on_back: Option<Then>,
    on_close: Option<Then>,
}

impl AttachPullRequest {
    pub fn new(id: impl Into<ElementId>, props: AttachPullRequestProps) -> AttachPullRequest {
        AttachPullRequest {
            id: id.into(),
            props,
            on_attach: None,
            on_back: None,
            on_close: None,
        }
    }

    /// Attaches it: the link or number, trimmed, and the person's word to start the task's branch from its head.
    pub fn on_attach(
        mut self,
        on: impl Fn(&str, bool, &mut Window, &mut App) + 'static,
    ) -> AttachPullRequest {
        self.on_attach = Some(Rc::new(on));
        self
    }

    /// From starting over, back to the link.
    pub fn on_back(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AttachPullRequest {
        self.on_back = Some(Rc::new(on));
        self
    }

    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AttachPullRequest {
        self.on_close = Some(Rc::new(on));
        self
    }
}

/// What it keeps across frames: what the person typed, whether they sent it empty, and whether they changed it since
/// the runtime refused it.
struct Kept {
    value: String,
    missing: bool,
    edited: bool,
    /// The refusal the last frame had: a new one is about what was sent, so the link isn't edited since.
    refused: Option<SharedString>,
}

impl RenderOnce for AttachPullRequest {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.attach_pull_request;
        let id = self.id;
        let props = self.props;
        let kept = window.use_keyed_state((id.clone(), "attach"), cx, {
            let (value, refused) = (props.default_value.to_string(), props.error.clone());
            move |_, _| Kept {
                value,
                missing: false,
                edited: false,
                refused,
            }
        });
        if kept.read(cx).refused != props.error {
            kept.update(cx, |kept, _| {
                kept.refused = props.error.clone();
                kept.edited = false;
            });
        }
        let close = {
            let on = self.on_close.clone();
            move |window: &mut Window, cx: &mut App| {
                if let Some(on) = &on {
                    on(window, cx);
                }
            }
        };
        let cancel = {
            let close = close.clone();
            Button::new((id.clone(), "cancel"), t.cancel)
                .variant(ButtonVariant::Quiet)
                .on_click(move |_, window, cx| close(window, cx))
                .into_any_element()
        };

        if let Some(start) = props.start {
            let attach = {
                let (on, kept) = (self.on_attach.clone(), kept.clone());
                Button::new((id.clone(), "start"), t.start)
                    .busy(props.busy)
                    .on_click(move |_, window, cx| {
                        let value = kept.read(cx).value.trim().to_owned();
                        if let Some(on) = &on {
                            on(&value, true, window, cx);
                        }
                    })
                    .into_any_element()
            };
            let mut items = vec![
                div()
                    .child(t.start_from(&start.name, &start.source))
                    .into_any_element(),
            ];
            if start.own > 0 {
                items.push(div().child(t.keeps(start.own.into())).into_any_element());
            }
            let mut dialog = Dialog::new(id.clone(), t.start_title(&start.name), close)
                .description(t.start_description(&start.name))
                .holding(props.busy)
                .width(WIDTH)
                .actions([cancel, attach])
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .child(bulleted((id.clone(), "list"), items, true, cx))
                        .children(
                            props
                                .error
                                .map(|error| Problem::new((id.clone(), "error"), error)),
                        ),
                );
            if let Some(back) = self.on_back {
                dialog = dialog.on_back(move |window, cx| back(window, cx));
            }
            return dialog.into_any_element();
        }

        // What is wrong with the link, at the link: nothing given, or the runtime's word on the one sent.
        let said = {
            let kept = kept.read(cx);
            match (kept.missing, &props.error) {
                (true, _) => Some(SharedString::from(t.empty)),
                (false, Some(error)) if !kept.edited => Some(error.clone()),
                _ => None,
            }
        };
        let submit = {
            let (on, kept) = (self.on_attach.clone(), kept.clone());
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let asked = kept.read(cx).value.trim().to_owned();
                if asked.is_empty() {
                    kept.update(cx, |kept, _| kept.missing = true);
                    window.refresh();
                    return;
                }
                if let Some(on) = &on {
                    on(&asked, false, window, cx);
                }
            })
        };
        let attach = {
            let submit = submit.clone();
            Button::new((id.clone(), "attach"), t.attach)
                .busy(props.busy)
                .on_click(move |_, window, cx| submit(window, cx))
                .into_any_element()
        };
        let mut field = Field::new((id.clone(), "link"))
            .aria_label(t.label)
            .placeholder(t.placeholder)
            .default_value(props.default_value.to_string())
            .invalid(said.is_some())
            .w_full()
            .on_change({
                let kept = kept.clone();
                move |value, window, cx| {
                    kept.update(cx, |kept, _| {
                        kept.value = value.to_string();
                        kept.missing = false;
                        kept.edited = true;
                    });
                    window.refresh();
                }
            });
        if let Some(said) = &said {
            field = field.description(said.clone());
        }
        Dialog::new(id.clone(), t.title, close)
            .description(t.description)
            .holding(props.busy)
            .width(WIDTH)
            .on_submit(move |window, cx| submit(window, cx))
            .actions([cancel, attach])
            .child(field)
            .children(said.map(|said| FieldError::new((id.clone(), "error"), said)))
            .into_any_element()
    }
}
