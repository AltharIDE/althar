//! An artifact's composer before its own chat starts (`ArtifactRoom.tsx`, `FirstWords`): going to it, or pointing at a part
//! of the artifact, starts the chat; what is sent before it is ready waits in its queue, with the parts pointed at, and
//! goes as it is. Its words, images, files, dictation and comments are the artifact's draft's, as its chat's composer's
//! are: they go on there once it starts.

use std::collections::HashSet;
use std::rc::Rc;

use crate::shared::composer::comments::GatheredComment;
use althar_contract::{AgentStatus, PlanStep, PlanStepKey};
use althar_kit::css::{Module, el};
use althar_kit::primitives::{Button, ButtonSize, ButtonVariant, Problem};
use althar_kit_composer::composer::{
    Composer, ComposerField, ComposerHandlers, ComposerProps, QueuedMessage,
};
use althar_words::words;
use gpui_kit::{
    App, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Task, Window,
    canvas, div, prelude::FluentBuilder as _,
};

use super::artifacts::ArtifactsModel;
use crate::features::project::talk::TalkModel;
use crate::shared::composer::attachments::{Attachments, Receiver, takes_images};
use crate::shared::composer::chips_view::comment_chips;
use crate::shared::composer::kit;
use crate::shared::conversation::composer::take_message;
use crate::shared::conversation::live_thread::{Composing, Hears};
use crate::shared::dictation::view::dictating;
use crate::shared::dictation::{Voice, voice_of};
use crate::shared::models::browser::Browsing;
use crate::shared::models::choice::Choice;
use crate::shared::models::view::{OnChoice, model_choice};
use crate::state::Saved;
use crate::views::live::scope;
use crate::views::{Goes, host};

static STYLES: Module = Module::new("renderer/features/canvases/ArtifactRoom.module.css");

pub struct FirstWords {
    model: ArtifactsModel,
    /// The canvas it is about, and its draft.
    canvas_id: String,
    draft: String,
    /// The coordinator's conversation, whose composer's pick answers unless another is picked here.
    talk: Option<Rc<TalkModel>>,
    composing: Composing,
    images: Attachments,
    voice: Option<Voice>,
    saved: Saved,
    goes: Goes,
    /// Who answers, picked in it before the chat starts.
    pick: Option<Choice>,
    /// Every model, behind its picker.
    browsing: Browsing,
    /// The parts pointed at that it started for already: given back, as a first message that couldn't go returns them, they
    /// don't start it again over why it couldn't.
    seen: HashSet<String>,
    /// Its field, where it can't be dictated in: a voice has the field it writes in.
    field: ComposerField,
    /// Its field had the caret as it was last drawn.
    focused: bool,
    _telling: Task<()>,
    _hears: Hears,
}

impl FirstWords {
    pub fn new(
        model: ArtifactsModel,
        canvas_id: &str,
        draft: String,
        talk: Option<Rc<TalkModel>>,
        saved: Saved,
        goes: Goes,
        cx: &mut Context<FirstWords>,
    ) -> FirstWords {
        let (scope, telling) = scope(model.workspace(), cx);
        let composing = Composing::of(&saved, &scope);
        let seen = (composing.comments.comments_of(&draft).into_iter())
            .map(|one| one.id)
            .collect();
        FirstWords {
            browsing: Browsing::new(model.workspace(), &saved, &scope),
            images: Attachments::new(
                &draft,
                &composing.drafts,
                composing.previews.clone(),
                &scope,
            )
            .on(model.workspace()),
            voice: voice_of(&saved, &draft, &scope, cx),
            _hears: composing.hear(&draft, &scope),
            composing,
            model,
            canvas_id: canvas_id.to_owned(),
            draft,
            talk,
            saved,
            goes,
            pick: None,
            seen,
            field: ComposerField::default(),
            focused: false,
            _telling: telling,
        }
    }

    pub fn set_talk(&mut self, talk: Option<Rc<TalkModel>>) {
        self.talk = talk;
    }

    /// The person is in its field.
    pub fn writing(&self) -> bool {
        let field = self.voice.as_ref().map_or(&self.field, Voice::field);
        field.focused()
    }

    fn agents(&self) -> Vec<AgentStatus> {
        let talk = self.talk.as_ref();
        talk.and_then(|talk| talk.agents()).unwrap_or_default()
    }

    /// Who answers once its chat starts, as its picker shows it; none where no one can yet.
    fn choice(&self) -> Option<Choice> {
        self.pick.clone().or_else(|| {
            let talk = self.talk.as_ref()?;
            talk.chosen(&*talk.head()?)
        })
    }

    fn lead(&self) -> Option<PlanStep> {
        self.choice().map(|choice| PlanStep {
            agent_id: choice.agent_id,
            effort: Some(choice.effort),
            key: PlanStepKey::Implement,
            model: choice.model,
            skipped: false,
            extra: Default::default(),
        })
    }

    fn receiver(&self) -> Receiver {
        let agent = self.choice().map(|choice| choice.agent_id);
        let models = self.talk.as_ref().and_then(|talk| talk.models());
        Receiver {
            name: agent
                .as_ref()
                .map(|id| {
                    let agents = self.agents();
                    let named = agents.iter().find(|agent| agent.id == *id);
                    named.map_or_else(|| id.clone(), |agent| agent.name.clone())
                })
                .unwrap_or_default(),
            takes: takes_images(
                models.as_ref().map(|models| models.as_slice()),
                agent.as_deref(),
            ),
        }
    }

    /// Going to its field says the person means to talk; its picker, attach button or microphone don't start it yet.
    fn look(&mut self) {
        let writing = self.writing();
        if writing && !self.focused {
            self.start();
        }
        self.focused = writing;
    }

    /// The person means to talk: its chat starts, or the one starting is waited for.
    fn start(&self) {
        // What its thread is, the artifact's own read says.
        drop(self.model.start(self.lead().as_ref()));
    }

    fn submit(&mut self, said: &str, cx: &mut Context<FirstWords>) {
        let receiver = self.receiver();
        let Composing {
            drafts,
            comments,
            previews,
            ..
        } = &self.composing;
        let going = self.images.props(&receiver);
        let bare = going.images.is_empty() && going.files.is_empty();
        if said.trim().is_empty() && comments.comments_of(&self.draft).is_empty() && bare {
            return;
        }
        // Not ready to go yet, the composer says why and keeps it all.
        let taken = take_message(
            &self.draft,
            &self.images,
            comments,
            previews,
            &receiver,
            said,
        );
        if let Some(message) = taken {
            let lead = self.lead();
            (self.model).send_soon(said, message, &self.draft, drafts, lead.as_ref());
        }
        cx.notify();
    }
}

impl Render for FirstWords {
    fn render(&mut self, window: &mut Window, cx: &mut Context<FirstWords>) -> impl IntoElement {
        let text = &words().app.projects.artifact_room;
        let me = cx.entity().downgrade();
        // Pointing at a part says the person means to talk: the chat starts.
        let comments = self.composing.comments.comments_of(&self.draft);
        let pointed = comments.iter().any(|one| !self.seen.contains(&one.id));
        self.seen.extend(comments.into_iter().map(|one| one.id));
        if pointed {
            self.start();
        }
        let receiver = self.receiver();
        let queued = self.model.queued(&self.canvas_id);
        let (images, files, note) = kit::attachments(&self.images.props(&receiver));
        let heard = |then: fn(&mut FirstWords, SharedString, &mut Context<FirstWords>)| {
            let me = me.clone();
            Rc::new(move |words: SharedString, _: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, cx| then(this, words, cx));
            }) as Rc<dyn Fn(SharedString, &mut Window, &mut App)>
        };
        let handlers = ComposerHandlers {
            on_change: Some(heard(|this, words, cx| {
                (this.composing.drafts).set_text(&this.draft, |_| words.to_string());
                cx.notify();
            })),
            on_submit: Some(heard(|this, words, cx| this.submit(&words, cx))),
            on_add_files: Some({
                let (images, receiver) = (self.images.clone(), receiver);
                Rc::new(move |files, _, _: &mut Window, cx: &mut App| {
                    images.add(kit::added(files), &receiver, &host(cx));
                })
            }),
            on_remove_image: Some(heard(|this, id, _| this.images.remove_image(&id))),
            on_remove_file: Some(heard(|this, id, _| this.images.remove_file(&id))),
            ..ComposerHandlers::default()
        };
        let (drafts, draft) = (self.composing.drafts.clone(), self.draft.clone());
        let mut composer = Composer::new(
            "artifact-first-words",
            ComposerProps {
                value: drafts.text(&draft).into(),
                placeholder: text.placeholder.into(),
                busy: queued.is_some(),
                queued: (queued.into_iter())
                    .map(|text| QueuedMessage {
                        id: "first".into(),
                        text: text.into(),
                        ..QueuedMessage::default()
                    })
                    .collect(),
                images,
                files,
                file_note: note,
                ..ComposerProps::default()
            },
        )
        .handlers(handlers)
        .field(&self.field)
        .comments(comment_chips(
            &self.composing.comments,
            &draft,
            &(Rc::new(|_: &GatheredComment, _: &mut Window, _: &mut App| {}) as _),
        ))
        .takes_focus(move || drafts.take_focus(&draft));
        let agents = self.agents();
        if let Some(choice) = self.choice().filter(|_| !agents.is_empty()) {
            let known = self.talk.as_ref().and_then(|talk| talk.models());
            let known = known.as_ref().map_or(&[][..], |known| known.as_slice());
            let me = me.clone();
            let picks: OnChoice = Rc::new(move |choice, _, cx| {
                let _ = me.update(cx, |this, cx| {
                    this.pick = Some(choice);
                    cx.notify();
                });
            });
            let picker = model_choice(
                "artifact-lead",
                text.lead,
                known,
                &agents,
                &choice,
                &self.saved,
                picks.clone(),
            );
            composer =
                composer.picker((self.browsing).offer(picker, known, &agents, &choice, picks));
        }
        let composer = dictating(composer, self.voice.as_ref(), &self.goes, window, cx);
        let mut first = el(&STYLES, "first").child(el(&STYLES, "empty"));
        if let Some(failed) = self.model.failed(&self.canvas_id) {
            let again = me.clone();
            first = first.element(
                Problem::new("artifact-chat-failed", failed)
                    .banner(true)
                    .action(
                        Button::new("artifact-chat-again", text.again)
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Quiet)
                            .on_click(move |_, _, cx| {
                                let _ = again.update(cx, |this, _| this.start());
                            }),
                    ),
            );
        }
        // Drawn after its field, which says as it is drawn whether the caret is in it.
        let look = canvas(
            |_, _, _| {},
            move |_, _, _, cx| {
                let looks = me.clone();
                cx.defer(move |cx| {
                    let _ = looks.update(cx, |this, _| this.look());
                });
            },
        );
        let every = self.browsing.over("artifact-models");
        first
            .element(composer)
            .element(look.absolute().size_0())
            .when_some(every, |first, every| {
                first.element(div().absolute().child(every))
            })
    }
}
