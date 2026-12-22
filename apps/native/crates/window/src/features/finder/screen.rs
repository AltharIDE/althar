//! The finder over the window (the renderer's `FinderView` under its model): opened on ⌘K, it finds a project, a task, a
//! setting or a command as the person types, and Enter goes there. Drawn by `view::finder`; what Enter opens is the
//! window's to do.

use std::rc::Rc;

use gpui_kit::{App, Context, Entity, IntoElement, Render, Subscription, Task, Window};
use jiff::Timestamp;

use super::entries::Borrowed;
use super::finder::{FinderFrom, FinderModel, FinderOpen, Opens};
use super::view::{FinderIntent, FinderShown, On, finder};
use crate::models::thread::project_of_thread;
use crate::navigation::{At, Place};
use crate::shared::composer::drafts::{Drafts, draft_key};
use crate::shared::dictation::view::shortcut;
use crate::shared::dictation::{Dictations, dictation};
use crate::state::Saved;
use crate::views::live::{Live, scope};
use crate::views::{Bar, Goes, Going};

pub struct FinderOverlay {
    workspace: String,
    model: FinderModel,
    goes: Goes,
    dictations: Dictations,
    _telling: Task<()>,
    _observing: Subscription,
}

impl FinderOverlay {
    /// The box, open over the window where the person is (`at`); `placing`, to choose where dictation said from anywhere
    /// goes.
    pub fn new(
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        at: &Place,
        placing: bool,
        cx: &mut Context<FinderOverlay>,
    ) -> FinderOverlay {
        let workspace = live.read(cx).workspace().clone();
        let (scope, telling) = scope(&workspace, cx);
        let open = FinderOpen {
            from: from(at, &live, cx),
            placing,
            remote: false,
            https_answers: false,
            dictation: dictation(cx).is_some(),
            // The settings' sections and the window's keys, once Settings and the window's shortcuts are ported.
            borrowed: Borrowed {
                dictate_key: shortcut(),
                ..Borrowed::default()
            },
            now: Rc::new(|| Timestamp::now().as_millisecond() as f64),
            drafts: Drafts::of(&saved, &scope),
        };
        let dictations = Dictations::of(&saved, &scope);
        FinderOverlay {
            workspace: workspace.id.clone(),
            model: FinderModel::new(workspace, &saved, open, &scope),
            goes,
            dictations,
            _telling: telling,
            _observing: cx.observe(&live, |this: &mut FinderOverlay, _, cx| {
                if !this.model.closed() {
                    this.model.refresh();
                    cx.notify();
                }
            }),
        }
    }

    pub fn closed(&self) -> bool {
        self.model.closed()
    }

    /// Opens it again, over where the person is now (`at`), or closes it where it is open: ⌘K pressed.
    pub fn toggle(&mut self, at: &Place, live: &Entity<Live>, cx: &mut Context<FinderOverlay>) {
        if self.model.closed() {
            self.model.reopen(from(at, live, cx));
        } else {
            self.model.close();
        }
        cx.notify();
    }

    /// What Enter opened, done as the window does it.
    fn go(&mut self, cx: &mut Context<FinderOverlay>) {
        for opens in self.model.take_opens() {
            let place = match opens {
                Opens::Home => Place::home(),
                Opens::Task { thread_id, .. } => Place::thread(thread_id),
                Opens::Project { project_id, .. } => Place::project(project_id),
                Opens::PlaceTask { thread_id } => {
                    self.model.close();
                    self.dictations.place_loose(&draft_key::task(&thread_id));
                    Place::thread(thread_id)
                }
                Opens::PlaceCoordinator { project_id } => {
                    self.model.close();
                    self.dictations
                        .place_loose(&draft_key::coordinator(&project_id));
                    Place::project(project_id)
                }
                Opens::Settings { section } => Place::on(
                    String::new(),
                    At::Settings {
                        section,
                        worker: None,
                    },
                ),
                // On this computer, wherever the finder is open.
                Opens::NewProject { .. } => {
                    self.goes.tell(Going::Bar(Bar::NewProject), cx);
                    continue;
                }
                Opens::Usage => {
                    self.goes.tell(Going::Usage, cx);
                    continue;
                }
                Opens::Dictate => {
                    self.goes.tell(Going::Dictate, cx);
                    continue;
                }
                // A link, what is copied, and a file in the editor are the shell's and the window's chrome's to do,
                // once they are ported.
                Opens::External { .. } | Opens::Copy { .. } | Opens::File { .. } => continue,
            };
            self.goes.go(place.in_workspace(self.workspace.clone()), cx);
        }
    }

    fn asked(&mut self, intent: FinderIntent, cx: &mut Context<FinderOverlay>) {
        let model = &self.model;
        match intent {
            FinderIntent::Typed(text) => model.type_text(&text),
            FinderIntent::Move(by) => model.move_by(by),
            FinderIntent::First => model.first(),
            FinderIntent::Last => model.last(),
            FinderIntent::Enter => model.enter(),
            FinderIntent::Pick(index) => model.pick(index),
            FinderIntent::Hover(index) => model.hover(index),
            FinderIntent::Close => model.close(),
            FinderIntent::Escape => model.escape(),
            FinderIntent::Backspace { empty } => model.backspace(empty),
            FinderIntent::Left { empty } => model.left(empty),
            FinderIntent::Tab => model.tab(),
            FinderIntent::Right { at_end } => model.right(at_end),
            FinderIntent::Actions => model.actions(),
            FinderIntent::ReadAgain => model.read_again(),
            FinderIntent::RankAgain => model.rank_again(),
            FinderIntent::RetryNotice => model.retry_notice(),
            FinderIntent::DismissNotice => model.dismiss_notice(),
        }
        self.go(cx);
        cx.notify();
    }
}

impl Render for FinderOverlay {
    fn render(&mut self, _: &mut Window, cx: &mut Context<FinderOverlay>) -> impl IntoElement {
        let me = cx.entity().downgrade();
        let on: On = Rc::new(move |intent: FinderIntent, _: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| this.asked(intent, cx));
        });
        finder(
            &FinderShown {
                shown: &self.model.shown(),
            },
            on,
        )
    }
}

/// Where the person is, as the box takes it: the project whose tab has the window, a task's its own, and the task.
fn from(at: &Place, live: &Entity<Live>, cx: &App) -> FinderFrom {
    let thread = match &at.at {
        At::Thread { thread_id } => Some(thread_id.clone()),
        _ => None,
    };
    let project_id = at.project_id().map(str::to_owned).or_else(|| {
        let snapshot = live.read(cx).workspace().synced().snapshot();
        project_of_thread(thread.as_deref()?, &snapshot)
    });
    FinderFrom { project_id, thread }
}
