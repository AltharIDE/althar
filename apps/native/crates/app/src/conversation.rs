//! The conversation on show, a task's or a project's coordinator's, beside which its page shows (`pages.rs`).

use althar_web_view::PagePane;
use althar_window::features::browser::opener::ConversationRuns;
use althar_window::features::browser::pages::Origin;
use althar_window::features::project::room::RunRef;
use althar_window::features::project::screen::ProjectScreen;
use althar_window::features::task::standing::Face;
use althar_window::shared::cards::run_of::RunOpen;
use althar_window::shared::composer::drafts::draft_key;
use althar_window::views::{TaskScreen, WindowView};
use futures_lite::future::BoxedLocal;
use gpui_kit::{AnyView, App, Entity, WeakEntity};

#[derive(Clone)]
pub enum Conversation {
    Task(Entity<TaskScreen>),
    Project(Entity<ProjectScreen>),
}

impl Conversation {
    pub fn shown(view: &Entity<WindowView>, cx: &App) -> Option<Conversation> {
        let view = view.read(cx);
        view.shown_thread()
            .map(Conversation::Task)
            .or_else(|| view.shown_project().map(Conversation::Project))
    }

    /// Whose page shows beside it.
    pub fn owner(&self, cx: &App) -> String {
        match self {
            Conversation::Task(thread) => {
                let thread = thread.read(cx);
                thread.task().unwrap_or(thread.thread_id()).to_owned()
            }
            Conversation::Project(project) => project.read(cx).project_id().to_owned(),
        }
    }

    /// Whether the conversation is the face shown, and what is beside it with it.
    pub fn talks(&self, cx: &App) -> bool {
        match self {
            Conversation::Task(thread) => thread.read(cx).face() == Face::Talk,
            Conversation::Project(_) => true,
        }
    }

    pub fn is_of(&self, owner: &str, cx: &App) -> bool {
        self.owner(cx) == owner
            || matches!(self, Conversation::Task(thread) if thread.read(cx).thread_id() == owner)
    }

    pub fn beside(&self, cx: &App) -> Option<AnyView> {
        match self {
            Conversation::Task(thread) => thread.read(cx).beside().cloned(),
            Conversation::Project(project) => project.read(cx).beside(cx),
        }
    }

    /// Shows `view` beside it, or nothing: whether it took it.
    pub fn set_beside(&self, view: Option<AnyView>, cx: &mut App) -> bool {
        match self {
            Conversation::Task(thread) => {
                thread.update(cx, |thread, cx| thread.set_beside(view, cx));
                true
            }
            Conversation::Project(project) => {
                project.update(cx, |project, cx| project.set_beside(view, cx))
            }
        }
    }

    /// The pane beside it, where it is a page's.
    pub fn pane(&self, cx: &App) -> Option<Entity<PagePane>> {
        self.beside(cx)?.downcast::<PagePane>().ok()
    }

    /// What it has of runs.
    pub fn with_runs<R>(&self, cx: &App, of: impl FnOnce(Option<&ConversationRuns<'_>>) -> R) -> R {
        match self {
            Conversation::Task(thread) => thread.read(cx).with_runs(of),
            Conversation::Project(project) => match project.read(cx).talk() {
                Some(talk) => talk.read(cx).with_runs(of),
                None => of(None),
            },
        }
    }

    /// Runs a run of its again, where it ran, its card in the conversation: whether it went.
    pub fn runs_again(&self, run: &RunOpen, cx: &App) -> BoxedLocal<bool> {
        match self {
            Conversation::Task(thread) => thread.read(cx).runs_again(run),
            Conversation::Project(project) => match project.read(cx).talk() {
                Some(talk) => talk.read(cx).model().plans().room().run_project(
                    run.task_id.as_deref(),
                    run.runnable_id.as_deref(),
                    &RunRef::default(),
                ),
                None => Box::pin(async { false }),
            },
        }
    }

    /// Asks who leads it, in the person's words, which show in it at once.
    pub fn asks_lead(&self, words: &str, cx: &mut App) {
        match self {
            Conversation::Task(thread) => {
                thread.update(cx, |thread, cx| thread.asks_lead(words, cx));
            }
            Conversation::Project(project) => {
                let talk = project.read(cx).talk().map(|talk| talk.read(cx).model());
                if let Some(model) = talk {
                    model.conversation().go(model.say_for(words));
                }
            }
        }
    }

    /// Where its page came from, for a tab of its own to go back to.
    pub fn origin(&self, cx: &App) -> Origin {
        match self {
            Conversation::Task(thread) => {
                let thread_id = thread.read(cx).thread_id().to_owned();
                Origin::Task {
                    draft: draft_key::task(&thread_id),
                    thread_id,
                }
            }
            Conversation::Project(project) => {
                let project_id = project.read(cx).project_id().to_owned();
                Origin::Project {
                    draft: draft_key::coordinator(&project_id),
                    project_id,
                }
            }
        }
    }

    pub fn downgrade(&self) -> Weak {
        match self {
            Conversation::Task(thread) => Weak::Task(thread.downgrade()),
            Conversation::Project(project) => Weak::Project(project.downgrade()),
        }
    }

    /// Takes what is beside it away, unless it is gone itself.
    pub fn clears(&self) -> impl Fn(&mut App) + 'static {
        let weak = self.downgrade();
        move |cx| {
            if let Some(shown) = weak.upgrade() {
                shown.set_beside(None, cx);
            }
        }
    }
}

/// A conversation that may be gone.
#[derive(Clone)]
pub enum Weak {
    Task(WeakEntity<TaskScreen>),
    Project(WeakEntity<ProjectScreen>),
}

impl Weak {
    pub fn upgrade(&self) -> Option<Conversation> {
        match self {
            Weak::Task(thread) => thread.upgrade().map(Conversation::Task),
            Weak::Project(project) => project.upgrade().map(Conversation::Project),
        }
    }
}
