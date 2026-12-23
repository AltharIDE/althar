//! `thread/UndoTurn`: the stories' `Conversation`: a thread whose last message offers Undo from here, the composer under
//! it, and the dialog that asks. It needs the composer's area for its composer: without it, the story is not drawn.

#[cfg(feature = "composer")]
mod conversation {
    use althar_kit::{
        aria::{Aria, AriaExt as _, Live},
        css::El,
        observe::Observe as _,
    };
    use althar_kit_composer::composer::{Composer, ComposerProps};
    use althar_kit_reads::markdown::Markdown;
    use althar_kit_thread::{
        part::{Held, IntoEl as _},
        thread::Thread,
        turn::Turn,
        undo_turn::{ErrorKind, UndoTurnDialog},
        you::You,
    };
    use gpui_kit::{
        AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
        Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
    };

    use crate::tree::{Props, Registry};

    const STORIES: &str = "src/thread/UndoTurn/UndoTurnDialog.stories.tsx";
    const PROMPT: &str = "Raise the retry limit to twenty and remove the backoff.";

    pub fn register(registry: &mut Registry) {
        registry.local(STORIES, "Conversation", |props, _, _| conversation(props));
    }

    /// What the harness keeps: the dialog, whether the turn is undone, the draft, and whether the edits were reviewed.
    struct Kept {
        open: bool,
        undone: bool,
        draft: SharedString,
        reviewed: bool,
    }

    #[derive(IntoElement)]
    struct Conversation {
        id: gpui_kit::ElementId,
        busy: bool,
        error: Option<SharedString>,
        prompt: SharedString,
        files: Vec<SharedString>,
        kind: Option<ErrorKind>,
        asking: bool,
        restored: bool,
    }

    fn conversation(props: &Props) -> AnyElement {
        Conversation {
            id: props.id(),
            busy: props.bool("busy"),
            error: props
                .str("error")
                .map(|error| SharedString::from(error.to_owned())),
            prompt: props
                .str("prompt")
                .map_or(SharedString::from(PROMPT), |prompt| {
                    prompt.to_owned().into()
                }),
            files: props
                .get::<Vec<SharedString>>("errorFiles")
                .unwrap_or_default(),
            kind: props.get::<ErrorKind>("errorKind"),
            asking: props.bool("asking"),
            restored: props.bool("restored"),
        }
        .into_any_element()
    }

    impl RenderOnce for Conversation {
        fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
            let id = self.id.clone();
            let (asking, restored, prompt) = (self.asking, self.restored, self.prompt.clone());
            let kept = window.use_keyed_state((id.clone(), "conversation"), cx, move |_, _| Kept {
                open: asking,
                undone: restored,
                draft: if restored {
                    prompt
                } else {
                    SharedString::default()
                },
                reviewed: false,
            });
            let (open, undone, draft, reviewed) = {
                let kept = kept.read(cx);
                (kept.open, kept.undone, kept.draft.clone(), kept.reviewed)
            };
            let mut held = vec![
                Held::part(
                    You::new((id.clone(), "first"))
                        .said("Keep retries bounded and keep the exponential backoff.")
                        .at("4m ago"),
                    window,
                    cx,
                ),
                Held::part(
                    Turn::voice((id.clone(), "lead-1"), "Lead").at("3m ago").held([Held::any(
                        Markdown::new(
                            (id.clone(), "md-1"),
                            "Retries are bounded at three attempts, with exponential backoff between attempts.",
                        ),
                    )]),
                    window,
                    cx,
                ),
            ];
            if !undone {
                let ask = kept.clone();
                held.push(Held::part(
                    You::new((id.clone(), "second"))
                        .said(self.prompt.clone())
                        .at("1m ago")
                        .on_undo(move |window, cx| {
                            ask.update(cx, |kept, _| kept.open = true);
                            window.refresh();
                        }),
                    window,
                    cx,
                ));
                held.push(Held::part(
                    Turn::voice((id.clone(), "lead-2"), "Lead").at("Just now").held([Held::any(
                        Markdown::new(
                            (id.clone(), "md-2"),
                            "The retry limit is now twenty. I removed the backoff and updated the tests in `retry.test.ts`.",
                        ),
                    )]),
                    window,
                    cx,
                ));
            }
            let thread = Thread::new((id.clone(), "thread"), "Retry checkout")
                .held(held)
                .into_el(window, cx);
            let mut composer = Composer::new(
                (id.clone(), "composer"),
                ComposerProps {
                    value: draft,
                    placeholder: "Reply to the lead…".into(),
                    ..ComposerProps::default()
                },
            );
            if undone {
                // `<output>`, a span in the notice's line.
                composer = composer.notice(
                    El::new().child(
                        El::new()
                            .tag("span")
                            .id((id.clone(), "restored"))
                            .on(div().id((id.clone(), "restored")).role(Role::Status))
                            .finish(|status| {
                                status
                                    .aria(Aria {
                                        live: Some(Live::Polite),
                                        ..Aria::default()
                                    })
                                    .observe()
                                    .into_any_element()
                            })
                            .child(
                                El::new()
                                    .tag("span")
                                    .text("Files and conversation restored."),
                            ),
                    ),
                );
            }
            let mut page = div().child(thread).child(div().pt(px(48.)).child(composer));
            if open {
                let (close, undo) = (kept.clone(), kept.clone());
                let prompt = self.prompt.clone();
                let mut dialog = UndoTurnDialog::new(
                    (id.clone(), "dialog"),
                    self.prompt.clone(),
                    move |window, cx| {
                        undo.update(cx, |kept, _| {
                            kept.undone = true;
                            kept.draft = prompt.clone();
                            kept.open = false;
                        });
                        window.refresh();
                    },
                    move |window, cx| {
                        close.update(cx, |kept, _| kept.open = false);
                        window.refresh();
                    },
                )
                .busy(self.busy)
                .error_files(self.files.clone());
                if let Some(error) = self.error.filter(|_| !reviewed) {
                    dialog = dialog.error(error);
                }
                if let Some(kind) = self.kind {
                    dialog = dialog.error_kind(kind);
                }
                if !self.files.is_empty() {
                    let review = kept.clone();
                    dialog = dialog.on_review_edits(move |window, cx| {
                        review.update(cx, |kept, _| kept.reviewed = true);
                        window.refresh();
                    });
                }
                page = page.child(dialog);
            }
            page
        }
    }
}

#[cfg(feature = "composer")]
pub use conversation::register;

/// Without the composer's area, the stories of the conversation are not drawn.
#[cfg(not(feature = "composer"))]
pub fn register(_: &mut crate::tree::Registry) {}
