//! The coordinator's card asking the person to stop, hold, restart, settle or accept a task, or answer its stuck step, as
//! the runtime keeps it (the renderer's `features/project/TaskAskOf.tsx`): its button does it as the task's own would,
//! Not now leaves it, and its title opens the task. What was pressed stays pressed until the card comes back answered;
//! what couldn't be done is said under it.
//!
//! Only its words are here. The component `TaskAskOf` is the view's, and its state the view model's: `busy` is the card
//! (`TaskAskContent`) the person answered, kept until the card comes back changed (the card is `busy` while it equals the
//! one shown), and `error`, the line under it; an answer clears `error`, sets `busy`, calls `AnswerTaskAsk { itemId, yes }`
//! and, refused, clears `busy` and sets `error` to the failure's words.

use althar_words::{types::AppProjectsTaskAsk, words};

/// The card's words.
pub fn text() -> &'static AppProjectsTaskAsk {
    &words().app.projects.task_ask
}
