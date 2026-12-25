//! A run on a worker, seen from the window of a workspace elsewhere, in a window of its own (Electron's
//! `main/browser/workerPreview.ts`): such a window has no page beside its conversations. Its page knows one live run: it
//! reaches the tunnel to it and nothing else, keeps nothing, and opens, downloads and asks for nothing. The tunnel goes
//! through that workspace's connection, asked of the window's thread as a run is reached, so one connected again since is
//! the one used. The preview closes with its workspace's window.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io;
use std::rc::Rc;
use std::sync::Arc;

use althar_client::Workspaces;
use althar_contract::Client;
use althar_kit::primitives::Button;
use althar_web::tunnels::{Tunnels, target_of};
use althar_web_view::{PageView, Standing};
use althar_words::words;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, IntoElement,
    ParentElement as _, PromptButton, PromptLevel, Render, Styled as _, TitlebarOptions, Window,
    WindowBounds, WindowOptions, div, px, size, white,
};

use crate::{pages, tunnels};

/// How many previews may be open at once.
const LIMIT: usize = 4;
/// How big one opens, in pixels of the page's (Electron's `workerPreview.ts`).
const OPENS_AT: (f32, f32) = (1080., 740.);

/// A client asked of the window's thread, by the workspace's id, and where it goes.
type Wanted = (String, async_channel::Sender<Option<Client>>);

struct Open {
    /// The workspace it is of, as its window knows it, and the run.
    workspace: String,
    launch: String,
    window: AnyWindowHandle,
}

/// The previews open, and the tunnels each workspace's runs are reached through.
pub struct Previews {
    wants: async_channel::Sender<Wanted>,
    tunnels: RefCell<HashMap<String, Arc<Tunnels>>>,
    open: RefCell<Vec<Open>>,
    /// Those whose window is opening, by workspace and run: a second press opens no second one.
    coming: RefCell<Vec<(String, String)>>,
    next: Cell<u64>,
}

impl Previews {
    pub fn new(workspaces: Rc<Workspaces>, cx: &App) -> Rc<Previews> {
        let (wants, wanted) = async_channel::unbounded::<Wanted>();
        cx.spawn(async move |_| {
            while let Ok((id, tell)) = wanted.recv().await {
                let client = (workspaces.workspace(&id))
                    .and_then(|workspace| workspace.calls().client().clone());
                let _ = tell.send(client).await;
            }
        })
        .detach();
        Rc::new(Previews {
            wants,
            tunnels: RefCell::default(),
            open: RefCell::default(),
            coming: RefCell::default(),
            next: Cell::new(0),
        })
    }

    /// The tunnels to a workspace's runs.
    fn tunnels_of(&self, workspace: &str) -> Arc<Tunnels> {
        let made = || {
            let (wants, id) = (self.wants.clone(), workspace.to_owned());
            Arc::new(tunnels::elsewhere(move || {
                let gone = || io::Error::other("the workspace isn't connected");
                let (tell, told) = async_channel::bounded(1);
                (wants.send_blocking((id.clone(), tell))).map_err(|_| gone())?;
                told.recv_blocking().ok().flatten().ok_or_else(gone)
            }))
        };
        let mut all = self.tunnels.borrow_mut();
        all.entry(workspace.to_owned()).or_insert_with(made).clone()
    }

    /// Opens a run's preview for the window on a workspace elsewhere, or brings forward the one open; whether `address` is
    /// a run's.
    pub fn open(self: &Rc<Self>, workspace: &str, address: &str, cx: &mut App) -> bool {
        let Some(target) = target_of(address) else {
            return false;
        };
        let there = cx.windows();
        (self.open.borrow_mut()).retain(|one| there.contains(&one.window));
        let shown = (self.open.borrow().iter())
            .find(|one| one.workspace == workspace && one.launch == target.launch_id)
            .map(|one| one.window);
        if let Some(window) = shown {
            let _ = window.update(cx, |_, window, _| {
                if !crate::quiet::on() {
                    window.activate_window();
                }
            });
            return true;
        }
        let coming = (workspace.to_owned(), target.launch_id.clone());
        let full = self.open.borrow().len() + self.coming.borrow().len() >= LIMIT;
        if full || self.coming.borrow().contains(&coming) {
            return true;
        }
        let number = self.next.get();
        self.next.set(number + 1);
        let owner = format!("preview-{number}");
        let tunnels = self.tunnels_of(workspace);
        let Ok(address) = tunnels.reach(&owner, &target) else {
            return true;
        };
        let bounds = Bounds::centered(None, size(px(OPENS_AT.0), px(OPENS_AT.1)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(words().main.app.preview.title.into()),
                ..Default::default()
            }),
            app_id: Some(althar_shell::desktop_id().into()),
            icon: crate::window_icon(),
            ..Default::default()
        };
        let ways = tunnels.ways(&owner);
        let held = Held { owner, tunnels };
        let opening = gpui_kit::open_window(options, cx, move |_, cx| {
            cx.new(|cx| Preview::new(address, ways, held, cx))
        });
        let (this, workspace) = (Rc::downgrade(self), workspace.to_owned());
        self.coming.borrow_mut().push(coming.clone());
        cx.spawn(async move |cx| {
            let opened = opening.await;
            let this = this.upgrade();
            // Its workspace's window closed meanwhile, where it isn't awaited any more.
            let awaited = this.as_ref().is_some_and(|this| {
                let mut all = this.coming.borrow_mut();
                let at = all.iter().position(|one| *one == coming);
                at.map(|at| all.remove(at)).is_some()
            });
            match opened {
                Ok((window, _)) if !awaited => {
                    let _ = window.update(cx, |_, window, _| window.remove_window());
                }
                Ok((window, _)) => {
                    if let Some(this) = this {
                        this.open.borrow_mut().push(Open {
                            workspace,
                            launch: target.launch_id,
                            window,
                        });
                    }
                }
                Err(error) => eprintln!("a preview didn't open: {error}"),
            }
        })
        .detach();
        true
    }

    /// A workspace's window has gone, and its previews with it.
    pub fn closed(&self, workspace: &str, cx: &mut App) {
        (self.coming.borrow_mut()).retain(|(one, _)| one != workspace);
        let gone: Vec<Open> = {
            let mut open = self.open.borrow_mut();
            let (gone, kept) = (open.drain(..)).partition(|one| one.workspace == workspace);
            *open = kept;
            gone
        };
        for one in gone {
            let _ = (one.window).update(cx, |_, window, _| window.remove_window());
        }
        self.tunnels.borrow_mut().remove(workspace);
    }
}

/// The tunnel a preview opened, let go with it.
struct Held {
    owner: String,
    tunnels: Arc<Tunnels>,
}

impl Drop for Held {
    fn drop(&mut self) {
        // Closing one waits on its own threads: never the window's.
        let (owner, tunnels) = (std::mem::take(&mut self.owner), self.tunnels.clone());
        std::thread::spawn(move || tunnels.release(&owner));
    }
}

/// What a preview's window holds: the page, and nothing round it.
struct Preview {
    page: Option<Entity<PageView>>,
    /// Where its page opens, for one that stopped to be loaded again.
    address: String,
    ways: Vec<althar_web::tunnels::Way>,
    /// The page's own dialog is being asked.
    asking: bool,
    /// What the window is called.
    title: String,
    _held: Held,
}

impl Preview {
    fn new(
        address: String,
        ways: Vec<althar_web::tunnels::Way>,
        held: Held,
        cx: &mut Context<Preview>,
    ) -> Preview {
        let mut preview = Preview {
            page: None,
            address,
            ways,
            asking: false,
            title: words().main.app.preview.title.into(),
            _held: held,
        };
        preview.load(cx);
        preview
    }

    /// Opens its page, in place of one that stopped.
    fn load(&mut self, cx: &mut Context<Preview>) {
        self.page = pages::confined(self.address.clone(), self.ways.clone(), cx);
        self.asking = false;
        if let Some(page) = &self.page {
            cx.observe(page, |_, _, cx| cx.notify()).detach();
        }
        cx.notify();
    }

    /// A dialog the page shows (`alert`, `confirm`), asked over the window: the page waits for it.
    fn ask(&mut self, window: &mut Window, cx: &mut Context<Preview>) {
        let Some(page) = self.page.clone().filter(|_| !self.asking) else {
            return;
        };
        let said = page.read(cx).dialog();
        let Some((kind, message)) = said.map(|(kind, says)| (kind.to_owned(), says.to_owned()))
        else {
            return;
        };
        let ok = PromptButton::ok(words().main.app.updates.ok);
        let buttons = match kind.as_str() {
            "alert" => vec![ok],
            _ => vec![
                ok,
                PromptButton::cancel(words().main.app.worker_snapshot.cancel),
            ],
        };
        let asked = window.prompt(PromptLevel::Info, &message, None, &buttons, cx);
        self.asking = true;
        cx.spawn(async move |this, cx| {
            let pressed = asked.await;
            page.update(cx, |page, cx| page.answer(pressed == Ok(0), cx));
            let _ = this.update(cx, |this, cx| {
                this.asking = false;
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Preview>) -> impl IntoElement {
        self.ask(window, cx);
        // By the page's own title, as a browser's window is; until it says one, a preview.
        let said = self.page.as_ref().map(|page| page.read(cx).title());
        if let Some(said) = said.filter(|said| !said.is_empty() && *said != self.title) {
            self.title = said.to_owned();
            window.set_window_title(&self.title);
        }
        let said = &words().app.projects.page_view;
        let instead = || {
            (div().size_full().bg(white()).flex().flex_col())
                .items_center()
                .justify_center()
                .gap(px(12.))
                .p(px(24.))
                .text_size(px(13.))
        };
        match self.page.clone() {
            None => instead().child(pages::no_engine()),
            Some(page) if *page.read(cx).standing() == Standing::Gone => {
                instead().child(said.gone).child(
                    Button::new("reload", said.reload)
                        .on_click(cx.listener(|preview, _, _, cx| preview.load(cx))),
                )
            }
            Some(page) => div().size_full().bg(white()).child(page),
        }
    }
}

#[cfg(all(test, feature = "test-hooks"))]
mod tests {
    use super::*;

    /// The words the window has, drawn now.
    fn painted(cx: &mut gpui_kit::VisualTestContext) -> String {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.keep_painted_text(true);
            althar_kit::observe::begin_frame(window);
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.update(|window, _| {
            let lines = althar_kit::observe::painted_text(window);
            lines
                .iter()
                .map(|line| line.text.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        })
    }

    /// A page that stopped, here for want of a helper to draw it, says so, and is asked for again.
    #[gpui_kit::test]
    fn a_preview_whose_page_stopped_says_so_and_loads_it_again(cx: &mut gpui_kit::TestAppContext) {
        cx.update(althar_kit::init);
        let tunnels = Arc::new(tunnels::elsewhere(|| Err(io::Error::other("nowhere"))));
        let held = Held {
            owner: "preview-1".into(),
            tunnels,
        };
        let web = althar_web::web::Web::new("no-helper".into(), std::env::temp_dir(), "t");
        web.set_cef(std::env::temp_dir());
        let (preview, cx) = cx.add_window_view(|_, cx| {
            let mut preview = Preview::new("http://localhost:1/".into(), Vec::new(), held, cx);
            preview.page =
                Some(cx.new(|cx| PageView::new(web, "http://localhost:1/".into(), None, None, cx)));
            preview
        });
        // Laid out, it asks for its helper, which there is none of.
        painted(cx);
        assert_eq!(painted(cx), "The page stopped. Reload");
        preview.update(cx, |preview, cx| preview.load(cx));
        // In a test, a page asked for again has no engine at all.
        assert_eq!(painted(cx), pages::no_engine());
    }

    /// On a computer no engine is made for, the window says so rather than standing empty.
    #[gpui_kit::test]
    fn a_preview_with_no_engine_says_why(cx: &mut gpui_kit::TestAppContext) {
        let tunnels = Arc::new(tunnels::elsewhere(|| Err(io::Error::other("nowhere"))));
        let held = Held {
            owner: "preview-1".into(),
            tunnels,
        };
        // No core is made in a test: a page has nothing to be drawn by.
        let (_, cx) = cx.add_window_view(|_, cx| {
            Preview::new("http://localhost:1/".into(), Vec::new(), held, cx)
        });
        assert_eq!(painted(cx), pages::no_engine());
    }
}
