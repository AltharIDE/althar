//! The finder over the window (the renderer's `FinderView` under its model): opened on ⌘K, it finds a project, a task, a
//! setting or a command as the person types, and Enter goes there. Drawn by `view::finder`; what Enter opens is the
//! window's to do.

use std::rc::Rc;

use althar_client::HERE;
use althar_kit::foundations::mod_key;
use gpui_kit::{
    App, ClipboardItem, Context, Entity, IntoElement, Render, Subscription, Task, Window,
};
use jiff::Timestamp;

use super::entries::{Borrowed, settings_sections};
use super::finder::{FinderFrom, FinderModel, FinderOpen, Opens};
use super::reveal_search::reveal_search;
use super::view::{FinderIntent, FinderShown, On, finder};
use crate::host::Hosted;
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
    host: Hosted,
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
        host: Hosted,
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
            remote: workspace.id != HERE,
            https_answers: false,
            dictation: dictation(cx).is_some(),
            borrowed: Borrowed {
                sections: settings_sections(),
                home_key: mod_key("1"),
                new_project_key: mod_key("N"),
                usage_key: mod_key("U"),
                dictate_key: shortcut(),
            },
            now: Rc::new(|| Timestamp::now().as_millisecond() as f64),
            drafts: Drafts::of(&saved, &scope),
        };
        let dictations = Dictations::of(&saved, &scope);
        FinderOverlay {
            workspace: workspace.id.clone(),
            model: FinderModel::new(workspace, &saved, open, &scope),
            goes,
            host,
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
            if let Some((thread, item)) = opens.reveals() {
                reveal_search(thread, item);
            }
            if let Some(place) = opens.place() {
                match &opens {
                    Opens::PlaceTask { thread_id } => {
                        self.model.close();
                        self.dictations.place_loose(&draft_key::task(thread_id));
                    }
                    Opens::PlaceCoordinator { project_id } => {
                        self.model.close();
                        self.dictations
                            .place_loose(&draft_key::coordinator(project_id));
                    }
                    _ => {}
                }
                self.goes.go(place.in_workspace(self.workspace.clone()), cx);
                continue;
            }
            match opens {
                Opens::Settings { section } => {
                    self.goes.tell(Going::OpenSettings(Some(section)), cx);
                }
                // On this computer, wherever the finder is open.
                Opens::NewProject { .. } => {
                    self.goes.tell(Going::Bar(Bar::NewProject(Vec::new())), cx);
                }
                Opens::Usage => {
                    self.goes.tell(Going::Usage, cx);
                }
                Opens::Dictate => {
                    self.goes.tell(Going::Dictate, cx);
                }
                Opens::External { url } => {
                    self.host.open_page(&url);
                }
                Opens::Copy { text } => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                // A file in the editor, once the window opens one from anywhere.
                Opens::File { .. } => {}
                Opens::Home
                | Opens::Task { .. }
                | Opens::Project { .. }
                | Opens::PlaceTask { .. }
                | Opens::PlaceCoordinator { .. } => {}
            }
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
