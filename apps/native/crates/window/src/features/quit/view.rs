//! Quit's question (`QuitDialog.tsx`), on the kit's dialog.

use std::rc::Rc;

use althar_kit_chrome::quit_work::{QuitWork, QuitWorkCounts, QuitWorkProps};

use super::{QuitModel, QuitSaid};

/// The dialog, while it is asked.
pub fn quit(model: &Rc<QuitModel>) -> Option<QuitWork> {
    let asked = model.asked()?;
    let answers = |said: QuitSaid| {
        let model = model.clone();
        move |_: &mut gpui_kit::Window, _: &mut gpui_kit::App| model.answer(said)
    };
    let work = asked.work;
    Some(
        QuitWork::new(
            "quit-work",
            QuitWorkProps {
                work: QuitWorkCounts {
                    leads: work.leads,
                    reviews: work.reviews,
                    runs: work.runs,
                    left: work.left,
                    terminals: work.terminals,
                },
                background: asked.background,
                update: asked.update.map(Into::into),
            },
        )
        .on_quit(answers(QuitSaid::Quit))
        .on_background(answers(QuitSaid::Background))
        .on_cancel(answers(QuitSaid::Cancel)),
    )
}
