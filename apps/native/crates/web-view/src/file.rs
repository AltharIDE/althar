//! A file in the desktop's viewer (`shared/files`' `FileViewer`), as a panel shows it: its page drawn by the helper
//! ([`althar_web::viewer`]), in the window's theme as that changes. The panel round it is the window's.

use std::path::PathBuf;
use std::rc::Rc;

use althar_kit::engine::Away;
use althar_kit::foundations::keys::primary_down;
use althar_kit::{ActiveTheme as _, Appearance};
use althar_web::protocol::PageId;
use althar_web::viewer::{self, Look, Viewed};
use althar_web::web::{PageEvent, Web};
use althar_words::words;
use gpui_kit::{
    App, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, Render, SharedString,
    Styled, Subscription, Task, Window, div,
};

use crate::PageView;
use crate::unopened::{Opens, ended_unseen, unopened};
use crate::waiting::{Place, Waiting};

/// The size a file opens at before the window lays it out.
const UNSHOWN: (u32, u32) = (800, 1000);

/// A file in the viewer.
pub struct FilePage {
    web: Web,
    /// The view that draws it, and the page it closes as it goes.
    page: Option<(Entity<PageView>, PageId)>,
    /// The theme its page is in.
    dark: bool,
    /// Why it couldn't be opened, where it couldn't.
    failed: Option<SharedString>,
    /// What stands in its place while the browser engine comes.
    waiting: Waiting,
    /// Opens the file in its own app, where its kind has one here.
    opens_app: Option<OpensApp>,
    /// Hears the page ask for that.
    _hears: Task<()>,
    /// Opens it, asked for again by Try again.
    opens: Opens<Self>,
    _opening: Task<()>,
    /// Hears the find key where the focus is in what holds the page: a panel takes it as it opens.
    _finds: Subscription,
}

/// Opens a file in the app its kind has.
pub type OpensApp = Rc<dyn Fn(&mut App)>;

fn is_dark(cx: &App) -> bool {
    cx.theme().appearance == Appearance::Dark
}

impl FilePage {
    /// Opens a file in the viewer at `bundle` once the browser engine is there (`ready`, which fetches it where it
    /// isn't), and draws it; `drawn` is told once it is there to be looked at. `asks` is both the file and the engine,
    /// asked for once more where the person tries again.
    pub fn new(
        web: Web,
        bundle: PathBuf,
        asks: impl Fn(&mut App) -> (Task<Option<Viewed>>, Task<Result<(), String>>) + 'static,
        opens_app: Option<OpensApp>,
        drawn: Rc<dyn Fn(&mut App)>,
        cx: &mut Context<Self>,
    ) -> Self {
        let opens: Opens<Self> = Rc::new(move |cx| {
            let (viewed, ready) = asks(cx);
            let (bundle, drawn) = (bundle.clone(), drawn.clone());
            cx.spawn(async move |this, cx| {
                let (viewed, ready) = (viewed.await, ready.await);
                let (say, said) = async_channel::bounded::<()>(1);
                let opened = this.update(cx, |this, cx| {
                    match (ready, viewed) {
                        (Ok(()), Some(viewed)) => this.open(bundle, viewed, say, cx),
                        (Err(why), _) => this.failed = Some(why.into()),
                        (_, None) => {
                            let gone = words().kit.files.file_viewer.trouble.gone;
                            this.failed = Some(gone.into());
                        }
                    }
                    cx.notify();
                });
                if opened.is_ok() && said.recv().await.is_ok() {
                    cx.update(|cx| drawn(cx));
                }
            })
        });
        althar_kit::engine::follow(cx);
        let opening = opens(cx);
        Self {
            web,
            page: None,
            dark: is_dark(cx),
            failed: None,
            waiting: Waiting::default(),
            opens_app,
            _hears: Task::ready(()),
            opens,
            _opening: opening,
            _finds: cx.observe_keystrokes(|this, event, window, cx| {
                let stroke = &event.keystroke;
                let finds = stroke.key.eq_ignore_ascii_case("f")
                    && primary_down(&stroke.modifiers)
                    && !stroke.modifiers.shift
                    && !stroke.modifiers.alt;
                if finds {
                    this.find(window, cx);
                }
            }),
        }
    }

    /// Opens Find on the page, which takes the focus, where that is on what the page is in. On the page itself, the key is
    /// the page's own.
    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((view, page)) = &self.page else {
            return;
        };
        let focus = view.focus_handle(cx);
        if focus.is_focused(window) || !focus.within_focused(window, cx) {
            return;
        }
        let Some(devtools) = self.web.devtools(*page) else {
            return;
        };
        window.focus(&focus, cx);
        cx.background_executor()
            .spawn(async move { viewer::find(&devtools) })
            .detach();
    }

    fn open(
        &mut self,
        bundle: PathBuf,
        viewed: Viewed,
        say: async_channel::Sender<()>,
        cx: &mut Context<Self>,
    ) {
        let (tell, events) = std::sync::mpsc::channel();
        self.dark = is_dark(cx);
        let look = Look {
            dark: self.dark,
            locale: althar_words::locale().tag(),
        };
        let (ask, asked) = async_channel::unbounded::<()>();
        if let Some(opens) = self.opens_app.clone() {
            self._hears = cx.spawn(async move |_, cx| {
                while asked.recv().await.is_ok() {
                    cx.update(|cx| opens(cx));
                }
            });
        }
        let opened = viewer::open(&self.web, bundle, viewed, look, UNSHOWN, move |event| {
            if viewer::asks_for_its_app(&event) {
                let _ = ask.try_send(());
                return;
            }
            if matches!(event, PageEvent::Frame { .. }) {
                let _ = say.try_send(());
            }
            let _ = tell.send(event);
        });
        match opened {
            Ok(page) => {
                let shown = self.web.clone();
                let view = cx.new(|cx| PageView::watching(shown, page, events, cx));
                self.holds(view, page, cx);
            }
            Err(why) => self.failed = Some(why.words().into()),
        }
    }

    /// Its page opened: drawn from here on, or said not to be there, where it goes before it drew.
    fn holds(&mut self, view: Entity<PageView>, page: PageId, cx: &mut Context<Self>) {
        cx.observe(&view, |this, view, cx| {
            let ours = this.page.as_ref().is_some_and(|(held, _)| *held == view);
            if ours && ended_unseen(&view, cx) {
                this.page = None;
                this.failed = Some(Away::Start.words().into());
                cx.notify();
            }
        })
        .detach();
        self.page = Some((view, page));
    }

    /// Opens it again, where it couldn't be: what was said of it goes at once.
    fn again(&mut self, cx: &mut Context<Self>) {
        self.failed = None;
        let opens = self.opens.clone();
        self._opening = opens(cx);
        cx.notify();
    }

    /// Its page as drawn, where it opened.
    pub fn page(&self) -> Option<&Entity<PageView>> {
        self.page.as_ref().map(|(view, _)| view)
    }

    /// Has the page follow the window's theme.
    fn follow(&mut self, cx: &App) {
        let dark = is_dark(cx);
        let Some((_, page)) = &self.page else { return };
        if self.dark == dark {
            return;
        }
        self.dark = dark;
        let Some(devtools) = self.web.devtools(*page) else {
            return;
        };
        cx.background_executor()
            .spawn(async move { viewer::set_dark(&devtools, dark) })
            .detach();
    }
}

impl Drop for FilePage {
    fn drop(&mut self) {
        // The view only shows the page: this opened it, and closes it.
        if let Some((_, page)) = self.page.take() {
            self.web.close(page);
        }
    }
}

impl Render for FilePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow(cx);
        let shows = (self.page.as_ref()).is_some_and(|(view, _)| view.read(cx).drawn());
        let failed_why = self.failed.clone();
        let place = Place {
            waits: self.page.is_none(),
            shows,
            failed: failed_why.as_deref(),
        };
        let scene = self.waiting.draw("file-engine", place, window, cx);
        let place = div().relative().size_full();
        if let Some((view, _)) = &self.page {
            return (place.child(div().absolute().inset_0().child(view.clone()))).children(scene);
        }
        let Some(why) = failed_why else {
            return place.children(scene);
        };
        let again = cx.listener(|this, _: &(), _, cx| this.again(cx));
        if let Some(scene) = scene {
            return place.child(scene.on_again(move |window, cx| again(&(), window, cx)));
        }
        let again = cx.listener(|this, _, _, cx| this.again(cx));
        place.child(unopened("file-again", None, why, again, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Heard;
    use gpui_kit::TestAppContext;
    use std::cell::Cell;

    /// An engine that couldn't be downloaded is asked for again by Try again, and what was said goes as it is.
    #[gpui_kit::test]
    fn trying_again_asks_for_the_engine_once_more(cx: &mut TestAppContext) {
        cx.update(althar_kit::init);
        let asked = Rc::new(Cell::new(0));
        let asks = {
            let asked = asked.clone();
            move |_: &mut App| {
                asked.set(asked.get() + 1);
                (Task::ready(None), Task::ready(Err("No network.".into())))
            }
        };
        let nowhere = std::env::temp_dir().join("althar-no-engine");
        let web = Web::new(nowhere.join("helper"), nowhere.clone(), "test");
        let page = cx.new(|cx| FilePage::new(web, nowhere, asks, None, Rc::new(|_| ()), cx));
        cx.run_until_parked();
        page.read_with(cx, |page, _| {
            assert_eq!(page.failed.as_deref(), Some("No network."));
        });
        page.update(cx, |page, cx| {
            page.again(cx);
            assert_eq!(page.failed, None, "said while it is asked for again");
        });
        cx.run_until_parked();
        assert_eq!(asked.get(), 2);
        page.read_with(cx, |page, _| assert!(page.failed.is_some()));
    }

    /// A page whose engine ended before it drew isn't waited for: it says so, and can be tried again.
    #[gpui_kit::test]
    fn a_page_gone_before_it_drew_is_said_not_to_have_started(cx: &mut TestAppContext) {
        cx.update(althar_kit::init);
        let asks = |_: &mut App| (Task::ready(None), Task::ready(Err("No network.".into())));
        let nowhere = std::env::temp_dir().join("althar-no-engine");
        let web = Web::new(nowhere.join("helper"), nowhere.clone(), "test");
        let page = {
            let web = web.clone();
            cx.new(|cx| FilePage::new(web, nowhere, asks, None, Rc::new(|_| ()), cx))
        };
        cx.run_until_parked();
        let (_events, heard) = std::sync::mpsc::channel();
        let view = cx.new(|cx| PageView::watching(web, 1, heard, cx));
        page.update(cx, |page, cx| {
            page.failed = None;
            page.holds(view.clone(), 1, cx);
        });
        view.update(cx, |view, cx| view.heard(Heard::Page(PageEvent::Gone), cx));
        cx.run_until_parked();
        page.read_with(cx, |page, _| {
            assert!(page.page.is_none());
            assert_eq!(page.failed.as_deref(), Some(Away::Start.words()));
        });
    }
}
