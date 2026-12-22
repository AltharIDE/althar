//! A chat started from the home's ask, before its thread has its words (the renderer's `ChatOpen.tsx`, `StartingChat`):
//! they show from the press, and what is written next waits in its composer, to go on in its thread's own once that is
//! made. From then on the chat is its conversation, as any task's shown inside another screen
//! ([`TaskScreen::aside`](crate::features::task::screen::TaskScreen::aside)).

use std::rc::Rc;

use althar_contract::ThreadItem;
use althar_kit_composer::composer::{Composer, ComposerHandlers, ComposerProps};
use althar_kit_thread::part::Held;
use althar_kit_thread::task_face::{TaskFace, clear};
use althar_kit_thread::virtual_blocks::{Block, Blocks, VirtualBlocks};
use althar_kit_thread::you::You;
use althar_words::words;
use gpui_kit::{App, Context, IntoElement, Render, SharedString, Window};

use crate::model::Scope;
use crate::shared::composer::drafts::{Drafts, Listening, draft_key};

pub struct StartingChat {
    title: String,
    /// What the person said, in the order they said it.
    said: Rc<Vec<(String, String)>>,
    drafts: Drafts,
    draft: String,
    blocks: Blocks,
    _hears: Listening,
}

impl StartingChat {
    pub fn new(
        task_id: &str,
        title: String,
        items: &[ThreadItem],
        drafts: Drafts,
        scope: &Scope,
    ) -> StartingChat {
        let draft = draft_key::chat(task_id);
        let said: Vec<(String, String)> = items
            .iter()
            .filter_map(|item| match item {
                ThreadItem::UserMessageItem(said) => {
                    Some((said.id.clone(), said.content.text.clone()))
                }
                _ => None,
            })
            .collect();
        let blocks = Blocks::new();
        blocks.set(
            said.iter()
                .map(|(id, _)| id.clone())
                .chain(["end".to_owned()])
                .map(|key| Block {
                    key: key.into(),
                    stop: None,
                    items: Vec::new(),
                })
                .collect(),
        );
        // Opened, its composer has the keys: what is typed goes to it.
        drafts.focus_draft(&draft, None);
        let told = scope.clone();
        StartingChat {
            title,
            said: Rc::new(said),
            _hears: drafts.subscribe(&draft, move || told.changed()),
            drafts,
            draft,
            blocks,
        }
    }
}

impl Render for StartingChat {
    fn render(&mut self, _: &mut Window, cx: &mut Context<StartingChat>) -> impl IntoElement {
        let said = self.said.clone();
        let list = VirtualBlocks::new(&self.blocks, move |at, _, _| match said.get(at) {
            Some((id, words)) => vec![Held::any(
                You::new(SharedString::from(id.clone())).said(words.clone()),
            )],
            None => vec![Held::El(clear())],
        })
        .label(self.title.clone());
        let me = cx.entity().downgrade();
        let (asks, draft) = (self.drafts.clone(), self.draft.clone());
        let composer = Composer::new(
            "starting-chat",
            ComposerProps {
                value: self.drafts.text(&self.draft).into(),
                placeholder: words().app.projects.chat_open.placeholder.into(),
                ..ComposerProps::default()
            },
        )
        .handlers(ComposerHandlers {
            on_change: Some(Rc::new(
                move |words: SharedString, _: &mut Window, cx: &mut App| {
                    let _ = me.update(cx, |this, cx| {
                        this.drafts.set_text(&this.draft, |_| words.to_string());
                        cx.notify();
                    });
                },
            )),
            // Kept until its thread is made, then in the thread's own composer.
            on_submit: Some(Rc::new(|_, _, _| {})),
            ..ComposerHandlers::default()
        })
        .takes_focus(move || asks.take_focus(&draft));
        TaskFace::new("starting-chat-face")
            .under(true)
            .blocks(&self.blocks, list)
            .composer(composer)
    }
}
