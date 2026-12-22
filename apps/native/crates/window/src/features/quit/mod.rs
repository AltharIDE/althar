//! Quit with work under way (the renderer's `features/quit`, `QuitDialog.tsx`, DEV-118), wherever the window is: the shell
//! asks what quitting would stop, and hears quit, keep working in the background, or cancel. Once each.

use std::cell::Cell;
use std::rc::Rc;

use althar_kit_chrome::quit_work::{QuitWork, QuitWorkProps};
use gpui_kit::{App, Context, IntoElement, ParentElement as _, Render, Window, div};

pub use althar_kit_chrome::quit_work::QuitWorkCounts;

/// What the person said to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitSaid {
    Quit,
    Background,
    Cancel,
}

/// What quitting would stop, whether going on in the background is on offer, and the version of an update that waits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuitAsked {
    pub work: QuitWorkCounts,
    pub background: bool,
    pub update: Option<String>,
}

/// Hears the answer.
type Answer = Rc<dyn Fn(QuitSaid, &mut App)>;

/// The question, over the window until it is answered.
pub struct QuitDialog {
    asked: QuitAsked,
    answer: Answer,
}

impl QuitDialog {
    /// `answer` hears what is said, once: Cancel where it is asked away unanswered.
    pub fn new(asked: QuitAsked, answer: impl FnOnce(QuitSaid, &mut App) + 'static) -> QuitDialog {
        let once = Cell::new(Some(answer));
        QuitDialog {
            asked,
            answer: Rc::new(move |said, cx| {
                if let Some(answer) = once.take() {
                    answer(said, cx);
                }
            }),
        }
    }

    /// The question goes unanswered, as another takes its place.
    pub fn leave(&self, cx: &mut App) {
        (self.answer)(QuitSaid::Cancel, cx);
    }
}

impl Render for QuitDialog {
    fn render(&mut self, _: &mut Window, _: &mut Context<QuitDialog>) -> impl IntoElement {
        let says = |said: QuitSaid| {
            let answer = self.answer.clone();
            move |_: &mut Window, cx: &mut App| answer(said, cx)
        };
        div().child(
            QuitWork::new(
                "quit",
                QuitWorkProps {
                    work: self.asked.work,
                    background: self.asked.background,
                    update: self.asked.update.clone().map(Into::into),
                },
            )
            .on_quit(says(QuitSaid::Quit))
            .on_background(says(QuitSaid::Background))
            .on_cancel(says(QuitSaid::Cancel)),
        )
    }
}
