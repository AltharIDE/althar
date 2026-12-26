//! The finder over the window (the renderer's `FinderView` under its model): opened on ⌘K, it finds a project, a task, a
//! setting or a command as the person types, and Enter goes there. Drawn by `view::finder`; what Enter opens is the
//! window's to do.

use std::rc::Rc;
use std::time::Duration;

use althar_client::{HERE, Workspace};
use althar_kit::foundations::mod_key;
use althar_kit::primitives::after_frame;
use althar_words::words;
use gpui_kit::{
    App, ClipboardItem, Context, Entity, IntoElement, Render, Subscription, Task, WeakFocusHandle,
    Window,
};

use super::entries::{Borrowed, settings_sections};
use super::finder::{FinderFrom, FinderModel, FinderOpen, Opens, Shown};
use super::reveal_search::reveal_search;
use super::view::{FinderIntent, FinderShown, On, finder};
use super::worker::Ranker;
use crate::host::Hosted;
use crate::model::Scope;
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
use crate::views::live::{Live, once_drawn};
use crate::views::{Bar, Goes, Going};

/// How long a read goes on before it is said: one that is answered sooner would say it for a frame, the rows under it
/// pushed down and back.
const SAID_AFTER: Duration = Duration::from_millis(150);

pub struct FinderOverlay {
    /// Its box takes the keys as it opens; not over a dialog that keeps them.
    takes_keys: bool,
    workspace: Rc<Workspace>,
    model: FinderModel,
    /// The editors here, and the one a file opens in.
    editors: EditorList,
    goes: Goes,
    host: Hosted,
    dictations: Dictations,
    /// What had the focus as it opened, while it is open: it goes back there as it closes.
    opener: Option<Option<WeakFocusHandle>>,
    /// The task chosen in it, as the window was last told, which reads it ahead.
    chosen: Option<String>,
    /// What the box was last drawn from: it is drawn again only as that changes.
    shown: Rc<Shown>,
    /// Waiting to say that it reads, and whether it has waited.
    reading: Option<Task<()>>,
    read_long: bool,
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
        // Told that something changed, it works out what it shows, and is drawn where that isn't what it showed.
        let (telling, told) = once_drawn();
        let scope = Scope::new(workspace.runtime().clone(), telling);
        let telling = cx.spawn(async move |this, cx| {
            while told.next().await {
                if this
                    .update(cx, |this: &mut FinderOverlay, cx| this.again(cx))
                    .is_err()
                {
                    break;
                }
            }
        });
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
            now: Rc::new(|| althar_words::clock::now().as_millisecond() as f64),
            ranker: Ranker::Apart,
            drafts: Drafts::of(&saved, &scope),
        };
        let dictations = Dictations::of(&saved, &scope);
        // What is typed and found is its own view's to draw: what is behind it isn't drawn again for a letter.
        let model = FinderModel::new(workspace.clone(), &saved, open, &scope.clone().apart());
        FinderOverlay {
            takes_keys: true,
            shown: Rc::new(model.shown()),
            reading: None,
            read_long: false,
            editors: EditorList::new(
                workspace.clone(),
                editors_elsewhere(&workspace.id, cx),
                Rc::new(EditorKept(PreferencesModel::new(preferences, &scope))),
                &scope,
            ),
            model,
            workspace,
            goes,
            host,
            dictations,
            opener: None,
            chosen: None,
            _telling: telling,
            _observing: cx.observe(&live, |this: &mut FinderOverlay, _, cx| {
                if !this.model.closed() {
                    this.again(cx);
                }
            }),
        }
    }

    pub fn closed(&self) -> bool {
        self.model.closed()
    }

    /// Works out what it shows now, and has it drawn where that isn't what it was drawn from. Enter pressed before what was
    /// typed is found opens it once it is, with no key to follow.
    fn again(&mut self, cx: &mut Context<FinderOverlay>) {
        let mut shown = self.model.shown();
        self.go(cx);
        let chosen = self.model.chosen_task();
        if self.chosen != chosen {
            self.chosen.clone_from(&chosen);
            let place = chosen
                .map(|thread_id| Place::on(self.workspace.id.clone(), At::Thread { thread_id }));
            self.goes.tell(Going::Chosen(place), cx);
        }
        match &shown.status {
            Some(status) if !status.retry && !self.read_long => {
                shown.status = None;
                if self.reading.is_none() {
                    self.reading = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(SAID_AFTER).await;
                        let _ = this.update(cx, |this, cx| {
                            this.read_long = true;
                            this.again(cx);
                        });
                    }));
                }
            }
            Some(_) => {}
            None => (self.reading, self.read_long) = (None, false),
        }
        if *self.shown != shown {
            self.shown = Rc::new(shown);
            cx.notify();
        }
    }

    /// Opens it again, over where the person is now (`at`), or closes it where it is open: ⌘K pressed.
    pub fn toggle(&mut self, at: &Place, live: &Entity<Live>, cx: &mut Context<FinderOverlay>) {
        if self.model.closed() {
            self.model.reopen(from(at, live, cx));
        } else {
            self.model.close();
        }
        self.again(cx);
    }

    /// Whether its box takes the keys as it opens.
    pub fn takes_keys(&mut self, takes: bool) {
        self.takes_keys = takes;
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
        // Another may be chosen before it is known.
        let chosen = self.model.chosen();
        cx.spawn(async move |this, cx| {
            if !opened.await {
                let _ = this.update(cx, |this, cx| {
                    let text = &words().app.projects.finder_view;
                    this.model.fail(chosen, text.not_opened);
                    this.again(cx);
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
            FinderIntent::Pick(key) => model.pick(&key),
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
        self.again(cx);
    }
}

impl Render for FinderOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<FinderOverlay>) -> impl IntoElement {
        self.keep_focus(window, cx);
        let me = cx.entity().downgrade();
        let on: On = Rc::new(move |intent: FinderIntent, _: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| this.asked(intent, cx));
        });
        let shown = FinderShown {
            shown: &self.shown,
            takes_keys: self.takes_keys,
        };
        finder(&shown, on)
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
