//! `dock/AcceptPeek`: a change ready to accept, in the dock: its pull request, who led and reviewed it, the files it
//! touches and its checks; at its foot, Accept (a merge button), or what comes first (a push, a ship, checks still
//! running), and Ask for changes, which opens a note in its place.
//!
//! The link to the host opens the page in the person's browser (`cx.open_url`), as the web's `target="_blank"` does.

use std::rc::Rc;

use althar_kit::{
    control::focus_handle,
    css::{El, Module, el},
    dom::{refocus, safe_href::safe_href},
    foundations::{BrandMark, CodeHost, Icon, IconName, vocabulary::CheckState},
    primitives::{
        Button, ButtonVariant, ChangeCheck, ChangedFile, Checks, Delta, FileChanges, MergeButton,
        MergeStanding, Model, ModelInfo, ModelList, ModelListPart, NoteForm, NoteFormText, Problem,
        ProblemSize, ProblemWords, Tooltip,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{peek_foot, peek_head_words, peek_section, peek_section_with};

static STYLES: Module = Module::new("dock/AcceptPeek/AcceptPeek.module.css");

/// What a story's JSON gives the peek beside its handlers and its error.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptPeekProps {
    pub title: SharedString,
    #[serde(default)]
    pub because: Option<SharedString>,
    pub repo: SharedString,
    pub number: u32,
    pub host: CodeHost,
    #[serde(default)]
    pub url: Option<SharedString>,
    pub lead: ModelInfo,
    #[serde(default)]
    pub reviewers: Vec<ModelInfo>,
    pub files: Vec<ChangedFile>,
    pub checks: Vec<ChangeCheck>,
    /// Commits made here that the pull request hasn't got.
    #[serde(default)]
    pub unpushed: u32,
    /// Commits on their way to it.
    #[serde(default)]
    pub going: u32,
    #[serde(default)]
    pub pushing: bool,
    /// Commits held, to ship.
    #[serde(default)]
    pub held: u32,
    #[serde(default)]
    pub shipping: bool,
    #[serde(default)]
    pub accepting: bool,
    #[serde(default)]
    pub standing: Option<MergeStanding>,
    #[serde(default)]
    pub sending_back: bool,
}

/// What a press does.
type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a press does with what it names: a note, a file's path.
type ActOn = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

/// A change ready to accept, in the dock.
#[derive(IntoElement)]
pub struct AcceptPeek {
    id: ElementId,
    props: AcceptPeekProps,
    on_accept: Option<Act>,
    on_bypass_queue: Option<Act>,
    on_push: Option<Act>,
    on_ship: Option<Act>,
    on_send_back: Option<ActOn>,
    on_open_file: Option<ActOn>,
    error: Option<ProblemWords>,
}

impl AcceptPeek {
    pub fn new(id: impl Into<ElementId>, props: AcceptPeekProps) -> AcceptPeek {
        AcceptPeek {
            id: id.into(),
            props,
            on_accept: None,
            on_bypass_queue: None,
            on_push: None,
            on_ship: None,
            on_send_back: None,
            on_open_file: None,
            error: None,
        }
    }

    pub fn on_accept(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AcceptPeek {
        self.on_accept = Some(Rc::new(on));
        self
    }

    pub fn on_bypass_queue(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AcceptPeek {
        self.on_bypass_queue = Some(Rc::new(on));
        self
    }

    pub fn on_push(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AcceptPeek {
        self.on_push = Some(Rc::new(on));
        self
    }

    pub fn on_ship(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AcceptPeek {
        self.on_ship = Some(Rc::new(on));
        self
    }

    pub fn on_send_back(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AcceptPeek {
        self.on_send_back = Some(Rc::new(on));
        self
    }

    pub fn on_open_file(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AcceptPeek {
        self.on_open_file = Some(Rc::new(on));
        self
    }

    pub fn error(mut self, error: impl Into<ProblemWords>) -> AcceptPeek {
        self.error = Some(error.into());
        self
    }
}

/// What the peek keeps: whether its note is open, and what was written in it.
#[derive(Default)]
struct Kept {
    sending: bool,
    draft: SharedString,
}

impl RenderOnce for AcceptPeek {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.dock.accept_peek;
        let id = self.id;
        let props = self.props;
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, |_, _| Kept::default());
        let (sending, draft) = {
            let kept = kept.read(cx);
            (kept.sending, kept.draft.clone())
        };
        let add: u32 = props.files.iter().map(|file| file.add).sum();
        let del: u32 = props.files.iter().map(|file| file.del).sum();
        let passed = props
            .checks
            .iter()
            .all(|check| matches!(check.state, CheckState::Passed | CheckState::Skipped));
        let link = safe_href(props.url.as_deref());
        let open_on = text.open_on_host(&props.repo, props.number as f64, &props.host.name);
        let pr = el(&STYLES, "pr")
            .when_some(props.host.brand, |pr, brand| {
                pr.glyph(BrandMark::new(brand).size(14.))
            })
            .child(el(&STYLES, "repo").tag("span").text(props.repo.clone()))
            .child(
                el(&STYLES, "number")
                    .tag("span")
                    .text(text.number(props.number as f64)),
            )
            .when_some(link, |pr, link| {
                let anchor = el(&STYLES, "github")
                    .tag("a")
                    .on(div()
                        .id((id.clone(), "host"))
                        .role(Role::Link)
                        .tab_index(0)
                        .aria_label(open_on.clone())
                        .on_click(move |_, _, cx| althar_kit::links::open(&link, cx)))
                    .observed()
                    .glyph(Icon::new(IconName::External).size(11.));
                pr.element(Tooltip::new(
                    (id.clone(), "host-tip"),
                    anchor.into_any_element(),
                    open_on.clone(),
                ))
            });
        let by = el(&STYLES, "by")
            .tag("p")
            .text(format!("{} ", text.led))
            .child(
                // `<Model className={s.model} />`: the peek's weight and colour on the model's own root.
                Model::new((id.clone(), "lead"), props.lead.clone())
                    .class(&STYLES, "model")
                    .el(),
            )
            .when(!props.reviewers.is_empty(), |by| {
                // `<span> · reviewed by <ModelList className={s.model} /></span>`, the paragraph's third item: its
                // models and the words between them in the span's own line. ModelList's inner span carries no class
                // and is left out: the engine makes a span that holds a chip a box, with a line of its own.
                by.child(
                    ModelList::new((id.clone(), "reviewers"), props.reviewers.clone())
                        .parts()
                        .into_iter()
                        .fold(
                            El::new().tag("span").text(format!(" · {} ", text.reviewed)),
                            |line, part| match part {
                                ModelListPart::Words(words) => line.text(words),
                                ModelListPart::Model(model) => {
                                    line.child(model.class(&STYLES, "model").el())
                                }
                            },
                        ),
                )
            });
        let files = {
            let mut changes = FileChanges::new((id.clone(), "files"), props.files.clone());
            if let Some(open) = self.on_open_file.clone() {
                changes = changes.on_open(move |path, window, cx| open(path, window, cx));
            }
            peek_section_with(
                &id,
                format!("{} +{add} −{del}", text.files.to_uppercase()).into(),
                text.files.into(),
                Some(Delta::new().added(add).removed(del).into_any_element()),
                [El::new().element(changes)],
            )
        };
        let checks = peek_section(
            &id,
            text.checks.into(),
            [match props.checks.is_empty() {
                true => el(&STYLES, "none").tag("p").text(text.no_checks),
                false => {
                    El::new().element(Checks::new((id.clone(), "checks"), props.checks.clone()))
                }
            }],
        );
        let wait = |words: String| el(&STYLES, "wait").tag("span").text(words);
        // Send back, which the note stands in for and gives focus back to (`useRefocus`).
        let back = focus_handle(&(id.clone(), "back").into(), window, cx);
        refocus((id.clone(), "refocus"), sending, &back, window, cx);
        let act = |on: &Option<Act>| {
            let on = on.clone();
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                if let Some(on) = &on {
                    on(window, cx)
                }
            }
        };
        let mut foot: Vec<El> = Vec::new();
        if sending {
            let (submitting, cancelling) = (kept.clone(), kept.clone());
            let send = self.on_send_back.clone();
            foot.push(
                El::new().element(
                    NoteForm::new(
                        (id.clone(), "note"),
                        move |note, window, cx| {
                            // Kept, so a send that fails can be tried again without writing it twice.
                            submitting.update(cx, |kept, _| {
                                kept.draft = note.clone();
                                kept.sending = false;
                            });
                            if let Some(send) = &send {
                                send(note, window, cx);
                            }
                        },
                        move |_, cx| cancelling.update(cx, |kept, _| kept.sending = false),
                    )
                    .default_value(draft)
                    .text(NoteFormText {
                        placeholder: Some(text.send_back_placeholder.into()),
                        submit: Some(text.send_note.into()),
                        cancel: Some(text.cancel.into()),
                        ..NoteFormText::default()
                    }),
                ),
            );
        } else {
            if props.held > 0 {
                if self.on_ship.is_some() {
                    foot.push(
                        El::new().element(
                            Button::new((id.clone(), "ship"), text.ship)
                                .variant(ButtonVariant::Signal)
                                .busy(props.shipping)
                                .on_click(act(&self.on_ship)),
                        ),
                    );
                }
                foot.push(wait(text.held(props.held as f64)));
            } else if props.unpushed > 0 && self.on_push.is_some() {
                foot.push(
                    El::new().element(
                        Button::new((id.clone(), "push"), text.push)
                            .variant(ButtonVariant::Signal)
                            .busy(props.pushing)
                            .on_click(act(&self.on_push)),
                    ),
                );
                foot.push(wait(text.unpushed(props.unpushed as f64)));
            } else if props.going > 0 {
                foot.push(wait(text.going(props.going as f64)));
            } else if passed || props.standing.is_some() {
                let mut merge = MergeButton::new((id.clone(), "accept"))
                    .words(text.accept)
                    .variant(ButtonVariant::Signal)
                    .standing(props.standing);
                if props.accepting {
                    merge = merge.busy(true);
                }
                if let Some(on) = self.on_accept.clone() {
                    merge = merge.on_merge(move |window, cx| on(window, cx));
                }
                if let Some(on) = self.on_bypass_queue.clone() {
                    merge = merge.on_bypass_queue(move |window, cx| on(window, cx));
                }
                foot.push(El::new().element(merge));
            } else {
                foot.push(wait(text.checks_first.into()));
            }
            let opening = kept.clone();
            foot.push(
                El::new().element(
                    Button::new((id.clone(), "send-back"), text.send_back)
                        .busy(props.sending_back)
                        .track_focus(&back)
                        .on_click(move |_, _, cx| {
                            opening.update(cx, |kept, _| kept.sending = true)
                        }),
                ),
            );
        }
        if let Some(error) = self.error {
            foot.push(
                el(&STYLES, "problem")
                    .tag("span")
                    .element(Problem::new((id.clone(), "error"), error).size(ProblemSize::Small)),
            );
        }
        El::new()
            .style("display", "contents")
            .children(peek_head_words(&id, props.title, props.because))
            .child(pr)
            .child(by)
            .child(files)
            .child(checks)
            .child(peek_foot(foot))
    }
}
