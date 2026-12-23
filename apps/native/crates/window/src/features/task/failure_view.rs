//! What went wrong with an action on Outputs, said in its card (the renderer's `features/task/Failure.tsx`): its sentence,
//! Try again where that may be all it takes, and, for a push that failed or git's own failure, all git said behind a quiet
//! Details, never in the sentence itself. Connecting the host, where it changes how the work goes up, is the card's own
//! action, so it isn't offered here again.

use std::rc::Rc;

use althar_kit::css::{El, el};
use althar_kit::primitives::{Button, ButtonSize, LinkButton, ProblemWords};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Window, div,
};

use super::model::GitSaid;
use super::screen::STYLES;

#[derive(IntoElement)]
pub struct Failure {
    id: ElementId,
    message: SharedString,
    more: Option<GitSaid>,
    on_retry: Option<Rc<dyn Fn()>>,
}

impl Failure {
    pub fn new(
        id: impl Into<ElementId>,
        message: impl Into<SharedString>,
        more: Option<GitSaid>,
    ) -> Failure {
        Failure {
            id: id.into(),
            message: message.into(),
            more,
            on_retry: None,
        }
    }

    /// Does again what failed, offered where trying again may be all it takes: a host that couldn't be reached, or didn't
    /// answer.
    pub fn on_retry(mut self, retry: impl Fn() + 'static) -> Failure {
        self.on_retry = Some(Rc::new(retry));
        self
    }
}

impl RenderOnce for Failure {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().app.task.failure;
        let open = window.use_keyed_state(self.id.clone(), cx, |_, _| false);
        let shown = *open.read(cx);
        let more = self.more.unwrap_or_default();
        // Broken as the problem it is said in breaks its words, which an element drawn apart doesn't inherit.
        let mut said = (El::new().tag("span"))
            .style("text-wrap", "pretty")
            .style("overflow-wrap", "anywhere")
            .text(self.message);
        if let Some(retry) = self.on_retry.filter(|_| more.may_go_again()) {
            said = said.text(" ").inline(
                Button::new("retry", t.retry)
                    .size(ButtonSize::Small)
                    .on_click(move |_, _, _| retry()),
            );
        }
        let Some(detail) = more.detail else {
            return El::new().child(said);
        };
        said = said.text(" ").inline(
            LinkButton::new("details", if shown { t.hide_details } else { t.details })
                .class(&STYLES, "failureMore")
                .expanded(shown)
                .on_click(move |_, _, cx| {
                    open.update(cx, |open, cx| {
                        *open = !*open;
                        cx.notify();
                    });
                }),
        );
        let mut failure = El::new().child(said);
        if shown {
            failure = failure.child(
                el(&STYLES, "failureDetail")
                    .tag("code")
                    .on(div().id("detail").overflow_y_scroll())
                    .text(detail),
            );
        }
        failure
    }
}

impl From<Failure> for ProblemWords {
    fn from(failure: Failure) -> ProblemWords {
        failure.into_any_element().into()
    }
}
