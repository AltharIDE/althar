//! A file in the desktop's viewer (`shared/files`' `FileViewer`), as a panel shows it: its page drawn by the helper
//! ([`althar_web::viewer`]), in the window's theme as that changes. The panel round it is the window's.

use std::path::PathBuf;
use std::rc::Rc;

use althar_kit::theme::colour;
use althar_kit::{ActiveTheme as _, Appearance};
use althar_web::protocol::PageId;
use althar_web::viewer::{self, Look, Viewed};
use althar_web::web::{PageEvent, Web};
use althar_words::words;
use gpui_kit::{
    App, AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString, Styled,
    Task, Window, div, px,
};

use crate::PageView;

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
    _opening: Task<()>,
}

fn is_dark(cx: &App) -> bool {
    cx.theme().appearance == Appearance::Dark
}

impl FilePage {
    /// Opens a file in the viewer at `bundle` once the browser engine is there (`ready`, which fetches it where it
    /// isn't), and draws it; `drawn` is told once it is there to be looked at.
    pub fn new(
        web: Web,
        bundle: PathBuf,
        viewed: impl Future<Output = Option<Viewed>> + 'static,
        ready: Task<Result<(), String>>,
        drawn: Rc<dyn Fn(&mut App)>,
        cx: &mut Context<Self>,
    ) -> Self {
        let opening = cx.spawn(async move |this, cx| {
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
        });
        Self {
            web,
            page: None,
            dark: is_dark(cx),
            failed: None,
            _opening: opening,
        }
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
        let opened = viewer::open(&self.web, bundle, viewed, look, UNSHOWN, move |event| {
            if matches!(event, PageEvent::Frame { .. }) {
                let _ = say.try_send(());
            }
            let _ = tell.send(event);
        });
        match opened {
            Ok(page) => {
                let shown = self.web.clone();
                let view = cx.new(|cx| PageView::watching(shown, page, events, cx));
                self.page = Some((view, page));
            }
            Err(why) => self.failed = Some(format!("{why:?}").into()),
        }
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow(cx);
        let place = div().relative().size_full();
        if let Some((view, _)) = &self.page {
            return place.child(div().absolute().inset_0().child(view.clone()));
        }
        let Some(why) = self.failed.clone() else {
            return place;
        };
        let theme = cx.theme().tokens;
        place.child(
            div()
                .p(px(16.))
                .text_size(px(13.))
                .text_color(colour(theme.t_2))
                .child(why),
        )
    }
}
