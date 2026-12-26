//! A canvas's page as its panel shows it (`CanvasHost.tsx`'s `CanvasPage`, ADR-104): a version drawn by the helper at
//! its own address, every file of it served from the artifact store ([`Canvases`]); or a canvas of boards laid out on
//! Althar's ground ([`Ground`]), pointed at and pinned. The panel round it is the window's
//! (`althar-window`'s `features::canvases`), as are its versions and comments.
//!
//! In Electron a view was laid over the window, so nothing of the window's could be drawn over it, and a picture stood
//! in for it under a dialog or a comment. Here it is drawn with the rest.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use althar_kit::engine::Away;
use althar_web::canvases::ground::{Ground, Laid, News};
use althar_web::canvases::shown::{Canvases, Seen};
use althar_web::canvases::views::CanvasTarget;
use althar_web::protocol::{PageId, ToHelper};
use althar_web::web::Web;
use althar_words::words;
use gpui_kit::{
    App, AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString, Styled,
    Task, Window, div,
};

use crate::PageView;
use crate::unopened::{Opens, ended_unseen, unopened};
use crate::waiting::{Place, Waiting};

/// The size a canvas opens at before the window lays it out.
const UNSHOWN: (u32, u32) = (1280, 800);

/// Hears what is said of the canvas: that it is drawn, and what the person does on a canvas of boards.
pub type Hears = Rc<dyn Fn(News, &mut App)>;

/// A canvas's page.
pub struct CanvasPage {
    web: Web,
    /// The view that draws it, and the page it closes as it goes.
    page: Option<(Entity<PageView>, PageId)>,
    ground: Option<Ground>,
    /// How often it loaded.
    loads: Arc<AtomicU64>,
    /// Why it couldn't be drawn, where it couldn't.
    failed: Option<SharedString>,
    /// What stands in its place while the browser engine comes.
    waiting: Waiting,
    /// Opens it, asked for again by Try again.
    opens: Opens<Self>,
    _opening: Task<()>,
}

impl CanvasPage {
    /// Opens a version in the helper once the browser engine is there (`ready`, which fetches it where it isn't) and
    /// draws it; `laid` is what a canvas of boards is laid out with. `ready` is asked once more where the person tries
    /// again.
    pub fn new(
        web: Web,
        canvases: Canvases,
        target: CanvasTarget,
        laid: Option<Laid>,
        ready: impl Fn(&mut App) -> Task<Result<(), String>> + 'static,
        hears: Hears,
        cx: &mut Context<Self>,
    ) -> Self {
        let opens: Opens<Self> = Rc::new(move |cx| {
            let ready = ready(cx);
            let (canvases, target) = (canvases.clone(), target.clone());
            let (laid, hears) = (laid.clone(), hears.clone());
            cx.spawn(async move |this, cx| {
                let ready = ready.await;
                let (say, said) = async_channel::unbounded::<News>();
                let opened = this.update(cx, |this, cx| {
                    match ready {
                        Ok(()) => this.open(&canvases, &target, laid, say, cx),
                        Err(why) => this.failed = Some(why.into()),
                    }
                    cx.notify();
                });
                if opened.is_err() {
                    return;
                }
                while let Ok(news) = said.recv().await {
                    cx.update(|cx| hears(news, cx));
                }
            })
        });
        althar_kit::engine::follow(cx);
        let opening = opens(cx);
        Self {
            web,
            page: None,
            ground: None,
            loads: Arc::default(),
            failed: None,
            waiting: Waiting::default(),
            opens,
            _opening: opening,
        }
    }

    fn open(
        &mut self,
        canvases: &Canvases,
        target: &CanvasTarget,
        laid: Option<Laid>,
        say: async_channel::Sender<News>,
        cx: &mut Context<Self>,
    ) {
        let (tell, events) = std::sync::mpsc::channel();
        // A page is there to be looked at once it is painted, each time it loads; boards once their ground says so.
        let drawn = laid.is_none().then(|| say.clone());
        let seen = Seen::default();
        let (loads, loaded) = (self.loads.clone(), seen.clone());
        let hear = move |event| {
            if seen.by(&event)
                && let Some(drawn) = &drawn
            {
                let _ = drawn.send_blocking(News::Drawn);
            }
            let _ = tell.send(event);
        };
        let opened = canvases.open(target, UNSHOWN.0, UNSHOWN.1, 1.0, hear, move |status| {
            loads.fetch_add(1, Ordering::SeqCst);
            loaded.loaded(status);
        });
        match opened {
            Ok(page) => {
                let shown = self.web.clone();
                let view = cx.new(|cx| PageView::watching(shown, page, events, cx));
                self.ground = laid.zip(self.web.devtools(page)).map(|(laid, devtools)| {
                    Ground::start(devtools, laid, move |news| {
                        let _ = say.send_blocking(news);
                    })
                });
                // Boards are moved around with the middle button, from wherever it is pressed.
                if let Some(ground) = self.ground.clone() {
                    view.update(cx, |view, _| {
                        view.panned_by(Box::new(move |hold| ground.hold(hold)));
                    });
                }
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
                (this.page, this.ground) = (None, None);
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

    /// The canvas's page, by its id in the helper, where it opened.
    pub fn id(&self) -> Option<PageId> {
        self.page.as_ref().map(|(_, page)| *page)
    }

    /// The canvas's page as drawn, where it opened.
    pub fn page(&self) -> Option<&Entity<PageView>> {
        self.page.as_ref().map(|(view, _)| view)
    }

    /// How often it loaded: what is asked of one load isn't answered by the next.
    pub fn loads(&self) -> u64 {
        self.loads.load(Ordering::SeqCst)
    }

    /// The ground a canvas of boards is laid out on, once it opened.
    pub fn ground(&self) -> Option<&Ground> {
        self.ground.as_ref()
    }

    /// Loads it again.
    pub fn reload(&self) {
        if let Some((_, page)) = &self.page {
            self.web.send(ToHelper::Move {
                page: *page,
                to: "reload".into(),
            });
        }
    }
}

impl Drop for CanvasPage {
    fn drop(&mut self) {
        // The view only shows the page: this opened it, and closes it.
        if let Some((_, page)) = self.page.take() {
            self.web.close(page);
        }
    }
}

impl Render for CanvasPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shows = (self.page.as_ref()).is_some_and(|(view, _)| view.read(cx).drawn());
        let failed_why = self.failed.clone();
        let place = Place {
            waits: self.page.is_none(),
            shows,
            failed: failed_why.as_deref(),
        };
        let scene = self.waiting.draw("canvas-engine", place, window, cx);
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
        let failed = words().kit.thread.canvas_panel.failed;
        let again = cx.listener(|this, _, _, cx| this.again(cx));
        place.child(unopened("canvas-again", Some(failed), why, again, cx))
    }
}
