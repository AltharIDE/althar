//! A canvas beside a conversation (`features/canvases/CanvasHost.tsx`, ADR-104), where what is on it is a page: a
//! version of the canvas drawn by the helper at its own address, every file of it served from the artifact store
//! ([`althar_web::canvases::shown::Canvases`]), in a panel with its title, which version it is, and Close.
//!
//! The panel stands in for the kit's `CanvasPanel`, which isn't ported yet: it is the kit's `SidePanel` with the
//! title and the version's words where the canvas panel has its own head. Not here yet, as the renderer had them:
//! stepping through versions and following the latest, comments and pins, the boards' bar, saving and downloading,
//! and the kinds drawn without a page (a document's Markdown, a diagram, a picture, a file in the viewer).

use std::rc::Rc;

use althar_kit::ActiveTheme as _;
use althar_kit::primitives::{SidePanel, SidePanelTitle};
use althar_kit::theme::colour;
use althar_web::canvases::shown::Canvases;
use althar_web::canvases::views::CanvasTarget;
use althar_web::protocol::PageId;
use althar_web::web::Web;
use althar_words::words;
use gpui_kit::{
    App, AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString, Styled,
    Window, div, px,
};

use crate::PageView;

/// The size a canvas opens at before the window lays it out.
const UNSHOWN: (u32, u32) = (1280, 800);

/// A canvas to show: which version of which, and how the panel names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenCanvas {
    pub target: CanvasTarget,
    pub title: String,
    /// How many versions the canvas has, where the window knows: the head says "Version 2 of 3".
    pub versions: Option<u32>,
}

/// What the head says of the version shown, in the canvas panel's words; nothing where the count isn't known.
pub fn version_words(open: &OpenCanvas) -> Option<String> {
    open.versions.map(|of| {
        words()
            .kit
            .thread
            .canvas_panel
            .version(f64::from(open.target.version), f64::from(of))
    })
}

/// What the pane asks of the window it is in.
type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// A canvas beside a conversation.
pub struct CanvasPane {
    web: Web,
    open: OpenCanvas,
    /// The canvas's page: the view that draws it, and the page it closes as it goes.
    page: Option<(Entity<PageView>, PageId)>,
    /// Why it couldn't be drawn, where it couldn't.
    failed: Option<SharedString>,
    on_close: Option<Act>,
}

impl CanvasPane {
    /// Opens `open`'s version in the helper and draws it. The browser engine must be there already.
    pub fn new(web: Web, canvases: &Canvases, open: OpenCanvas, cx: &mut Context<Self>) -> Self {
        let (tell, events) = std::sync::mpsc::channel();
        let opened = canvases.open(&open.target, UNSHOWN.0, UNSHOWN.1, 1.0, move |event| {
            let _ = tell.send(event);
        });
        let (page, failed) = match opened {
            Ok(page) => {
                let shown = web.clone();
                let view = cx.new(|cx| PageView::watching(shown, page, events, cx));
                (Some((view, page)), None)
            }
            Err(why) => (None, Some(format!("{why:?}").into())),
        };
        Self {
            web,
            open,
            page,
            failed,
            on_close: None,
        }
    }

    /// What the window does as the person closes the canvas (the pane goes from beside the conversation).
    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(on));
        self
    }

    pub fn open(&self) -> &OpenCanvas {
        &self.open
    }

    /// The canvas's page as drawn, where it opened.
    pub fn page(&self) -> Option<&Entity<PageView>> {
        self.page.as_ref().map(|(view, _)| view)
    }
}

impl Drop for CanvasPane {
    fn drop(&mut self) {
        // The view only shows the page: the pane opened it, and closes it.
        if let Some((_, page)) = self.page.take() {
            self.web.close(page);
        }
    }
}

impl Render for CanvasPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let closed = self.on_close.clone();
        let mut panel = SidePanel::new(
            "canvas-panel",
            SharedString::from(self.open.title.clone()),
            move |window, cx| {
                if let Some(closed) = &closed {
                    closed(window, cx);
                }
            },
        )
        .head(SidePanelTitle::new(
            "canvas-title",
            SharedString::from(self.open.title.clone()),
        ));
        if let Some(version) = version_words(&self.open) {
            panel = panel.head(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(colour(theme.t_3))
                    .child(SharedString::from(version)),
            );
        }
        let body = div().relative().flex_1().min_h(px(0.)).w_full();
        let body = match (&self.page, &self.failed) {
            (Some((view, _)), _) => body.child(div().absolute().inset_0().child(view.clone())),
            (None, failed) => body.child(
                div()
                    .p(px(16.))
                    .text_size(px(13.))
                    .text_color(colour(theme.t_2))
                    .child(SharedString::from(
                        words().kit.thread.canvas_panel.failed.to_owned(),
                    ))
                    .children(failed.clone().map(|why| {
                        div()
                            .text_size(px(12.))
                            .text_color(colour(theme.t_3))
                            .child(why)
                    })),
            ),
        };
        panel.child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(version: u32, versions: Option<u32>) -> OpenCanvas {
        OpenCanvas {
            target: CanvasTarget {
                project_id: "proj_0123456789abcdef0123456789abcdef".into(),
                canvas_id: "cnv_0123456789abcdef0123456789abcdef".into(),
                version,
                manifest: "0".repeat(64),
                boards: false,
            },
            title: "Plan".into(),
            versions,
        }
    }

    #[test]
    fn the_head_says_which_version_of_how_many_where_the_count_is_known() {
        assert_eq!(
            version_words(&open(2, Some(3))),
            Some(words().kit.thread.canvas_panel.version(2.0, 3.0))
        );
        assert_eq!(version_words(&open(2, None)), None);
    }
}
