//! The finder over the window (the renderer's `FinderView` under its model): opened on ⌘K, it finds a project, a task, a
//! setting or a command as the person types, and Enter goes there. Drawn by `view::finder`; what Enter opens is the
//! window's to do.

use std::rc::Rc;

use althar_client::{HERE, Workspace};
use althar_kit::foundations::mod_key;
use althar_kit::primitives::after_frame;
use althar_words::words;
use gpui_kit::{
    App, ClipboardItem, Context, Entity, IntoElement, Render, Subscription, Task, WeakFocusHandle,
    Window,
};
use jiff::Timestamp;

use super::entries::{Borrowed, settings_sections};
use super::finder::{FinderFrom, FinderModel, FinderOpen, Opens};
use super::reveal_search::reveal_search;
use super::view::{FinderIntent, FinderShown, On, finder};
use super::worker::Ranker;
use crate::host::Hosted;
use crate::navigation::{At, Place};
use crate::shared::code::code_host::{OpenCodeAt, open_code_in};
use crate::shared::code::open_in::{EditorKept, EditorList};
use crate::shared::code::view::editors_elsewhere;
use crate::shared::composer::drafts::{Drafts, draft_key};
use crate::shared::dictation::view::shortcut;
use crate::shared::dictation::{Dictations, dictation};
use crate::shared::tasks::by_thread::project_of_thread;
use crate::shared::window::preferences::{PreferenceStore, PreferencesModel};
use crate::state::Saved;
use crate::views::live::{Live, scope};
use crate::views::{Bar, Goes, Going};

pub struct FinderOverlay {
    workspace: Rc<Workspace>,
    model: FinderModel,
    /// The editors here, and the one a file opens in.
    editors: EditorList,
    goes: Goes,
    host: Hosted,
    dictations: Dictations,
    /// What had the focus as it opened, while it is open: it goes back there as it closes.
    opener: Option<Option<WeakFocusHandle>>,
    _telling: Task<()>,
    _observing: Subscription,
}

/// What the box is opened for, with where the person is.
pub enum OpenedFor<'a> {
    /// To find something and go there.
    Going(&'a Place),
    /// To choose where dictation said from anywhere goes.
    Placing(&'a Place),
}

impl FinderOverlay {
    /// The box, open over the window.
    pub fn new(
        live: Entity<Live>,
        goes: Goes,
        host: Hosted,
        saved: Saved,
        preferences: &Rc<PreferenceStore>,
        opened: OpenedFor<'_>,
        cx: &mut Context<FinderOverlay>,
    ) -> FinderOverlay {
        let (at, placing) = match opened {
            OpenedFor::Going(at) => (at, false),
            OpenedFor::Placing(at) => (at, true),
        };
        let workspace = live.read(cx).workspace().clone();
        let (scope, telling) = scope(&workspace, cx);
        let open = FinderOpen {
            from: from(at, &live, cx),
            placing,
            remote: workspace.id != HERE,
            dictation: dictation(cx).is_some(),
            borrowed: Borrowed {
                sections: settings_sections(),
                home_key: mod_key("1"),
                new_project_key: mod_key("N"),
                usage_key: mod_key("U"),
                dictate_key: shortcut(),
            },
            now: Rc::new(|| Timestamp::now().as_millisecond() as f64),
            ranker: Ranker::Apart,
            drafts: Drafts::of(&saved, &scope),
        };
        let dictations = Dictations::of(&saved, &scope);
        // Enter pressed before what was typed is found opens it once it is, with no key to follow.
        cx.observe_self(|this, cx| this.go(cx)).detach();
        // What is typed, hovered and found concerns the finder alone, which every intent of the person's notifies at once: the
        // window under it isn't drawn again by the letter.
        let found = scope.clone().apart();
        FinderOverlay {
            editors: EditorList::new(
                workspace.clone(),
                editors_elsewhere(&workspace.id, cx),
                Rc::new(EditorKept(PreferencesModel::new(preferences, &scope))),
                &scope,
            ),
            model: FinderModel::new(workspace.clone(), &saved, open, &found),
            workspace,
            goes,
            host,
            dictations,
            opener: None,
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

    /// Keeps what had the focus as it opens, and gives it back as it closes: where that still shows, and nothing it opened
    /// took the focus since.
    fn keep_focus(&mut self, window: &mut Window, cx: &mut App) {
        match (self.model.closed(), self.opener.take()) {
            (false, None) => self.opener = Some(window.focused(cx).map(|had| had.downgrade())),
            (true, Some(had)) => after_frame(window, cx, move |window, cx| {
                let taken = (window.focused(cx)).is_some_and(|focus| focus.is_rendered(window));
                let had = had.and_then(|had| had.upgrade());
                if let Some(had) = had.filter(|had| !taken && had.is_rendered(window)) {
                    had.focus(window, cx);
                }
            }),
            (_, opener) => self.opener = opener,
        }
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
                self.goes
                    .go(place.in_workspace(self.workspace.id.clone()), cx);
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
                Opens::File { thread_id, path } => self.open_file(thread_id, path, cx),
                Opens::Home
                | Opens::Task { .. }
                | Opens::Project { .. }
                | Opens::PlaceTask { .. }
                | Opens::PlaceCoordinator { .. } => {}
            }
        }
    }

    /// Opens a file in the editor files open in; with none here, goes to where one is chosen. One that wouldn't open says
    /// so in the box, to try again.
    fn open_file(&self, thread_id: String, path: String, cx: &mut Context<FinderOverlay>) {
        let Some(editor) = self.editors.main() else {
            let section = Some("editor-and-browser".to_owned());
            return self.goes.tell(Going::OpenSettings(section), cx);
        };
        let opened = open_code_in(
            &self.workspace,
            editors_elsewhere(&self.workspace.id, cx),
            &OpenCodeAt {
                thread_id,
                editor: editor.id,
                path,
                line: None,
            },
        );
        cx.spawn(async move |this, cx| {
            if !opened.await {
                let _ = this.update(cx, |this, cx| {
                    this.model.fail(words().app.projects.finder_view.not_opened);
                    cx.notify();
                });
            }
        })
        .detach();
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<FinderOverlay>) -> impl IntoElement {
        self.keep_focus(window, cx);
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
