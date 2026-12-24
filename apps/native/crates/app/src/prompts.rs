//! A question of the system's on Linux, which has no box of its own to ask one in (Electron's `showMessageBox` has GTK's):
//! asked over the window, drawn as the kit's dialog is, where GPUI's fallback is a white box no key or screen reader finds its
//! way in. (The kit's own opens on a layer GPUI has painted by the time it draws a question.) A Mac and Windows ask in the
//! system's.

use std::rc::Rc;

use althar_kit::ActiveTheme as _;
use althar_kit::control::shadows;
use althar_kit::observe::Observe as _;
use althar_kit::primitives::{Button, ButtonVariant};
use althar_kit::text::Typed as _;
use althar_kit::theme::colour;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, PromptButton,
    PromptResponse, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, px,
};

struct Question {
    message: SharedString,
    detail: Option<SharedString>,
    answers: Vec<PromptButton>,
    /// Each answer's; the first has the keys as it is asked, so Enter gives it.
    keys: Vec<FocusHandle>,
}

impl EventEmitter<PromptResponse> for Question {}

impl Focusable for Question {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.keys[0].clone()
    }
}

/// What answers with one of them, by its place.
fn answers(question: &Entity<Question>, at: usize) -> Rc<dyn Fn(&mut App)> {
    let question = question.downgrade();
    Rc::new(move |cx| {
        let _ = question.update(cx, |_, cx| cx.emit(PromptResponse(at)));
    })
}

impl Render for Question {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Question>) -> impl IntoElement {
        let me = cx.entity();
        let theme = cx.theme().tokens;
        // As they are asked, the safe one first and the one that does it last, as the kit's dialogs have them.
        let buttons = self.answers.iter().enumerate().map(|(at, answer)| {
            let does = answers(&me, at);
            let button = Button::new(("prompt", at), answer.label().clone())
                .track_focus(&self.keys[at])
                .on_click(move |_, _, cx| does(cx));
            match answer.is_cancel() {
                true => button.variant(ButtonVariant::Quiet),
                false => button,
            }
        });
        let buttons: Vec<_> = buttons.collect();
        let (paper, line) = (colour(theme.paper), colour(theme.line_2));
        let title = div()
            .id("question")
            .role(Role::Heading)
            .aria_level(2)
            .aria_label(self.message.clone())
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colour(theme.t_1))
            .child(self.message.clone())
            .observe();
        let detail = self.detail.clone().map(|detail| {
            div()
                .mt(px(8.))
                .text_size(px(13.))
                .text_color(colour(theme.t_2))
                .child(detail)
        });
        let question = div()
            .id("system-question")
            .role(Role::Dialog)
            .aria_label(self.message.clone())
            .when_some(self.detail.clone(), |question, detail| {
                question.aria_description(detail)
            })
            .root_type(cx.theme())
            .on_key_down(cx.listener(Question::key))
            .flex()
            .flex_col()
            .w(px(420.).min(window.viewport_size().width - px(32.)))
            .px(px(22.))
            .pt(px(20.))
            .pb(px(18.))
            .bg(paper)
            .border_1()
            .border_color(line)
            .rounded(px(14.))
            .shadow(shadows(theme.lift_dialog))
            .child(title)
            .children(detail)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .mt(px(20.))
                    .children(buttons),
            )
            .observe();
        div()
            .size_full()
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .pt(window.viewport_size().height * 0.18)
            .bg(colour(theme.scrim))
            .child(question)
    }
}

impl Question {
    /// Escape gives the answer that does nothing; Tab goes round the answers, and nowhere past them.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Question>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                if let Some(at) = self.answers.iter().position(PromptButton::is_cancel) {
                    cx.emit(PromptResponse(at));
                }
            }
            "tab" => {
                let all = self.keys.len();
                let at = (self.keys.iter()).position(|keys| keys.is_focused(window));
                let next = match (at, event.keystroke.modifiers.shift) {
                    (None, _) => 0,
                    (Some(at), false) => (at + 1) % all,
                    (Some(at), true) => (at + all - 1) % all,
                };
                window.focus(&self.keys[next], cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

/// Asks the system's questions so, where it has no box of its own; and wherever a spec drives the app, as none can press
/// the system's, but for the one that is about it (`ALTHAR_SYSTEM_BOXES=1`).
pub fn set_up(cx: &mut App) {
    let driven = cfg!(feature = "test-hooks")
        && std::env::var_os("ALTHAR_DRIVER").is_some()
        && std::env::var_os("ALTHAR_SYSTEM_BOXES").is_none();
    if !cfg!(target_os = "linux") && !driven {
        return;
    }
    cx.set_prompt_builder(|_, message, detail, answers, handle, window, cx| {
        let question = cx.new(|cx| Question {
            message: message.to_owned().into(),
            detail: (detail.filter(|detail| !detail.is_empty()))
                .map(|detail| detail.to_owned().into()),
            answers: answers.to_vec(),
            keys: (answers.iter()).map(|_| cx.focus_handle()).collect(),
        });
        handle.with_view(question, window, cx)
    });
}
