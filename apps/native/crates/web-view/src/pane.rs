//! A page beside a conversation, with its bar (`features/browser/PageView.tsx`, ADR-100): the kit's `PagePanel` over
//! the page [`PageView`] draws, in the kit's `PageFrame`. What the bar shows is what the pages' keeper says of the
//! owner's page ([`Beside::state`]), and each press goes to it: back, forward, again, stop, an address typed, the
//! viewport, clearing what the page kept, opening it in the person's browser, closing it.
//!
//! The page is laid out where the frame keeps its place: the frame's own size for `fit`, else a device's, scaled down
//! to fit the frame's well (`devices::placed`), as the main process laid Electron's view.
//!
//! Not here yet, as the renderer had them: comments on the page (pointing, pins, the comment box), the run a page
//! shows (stopped, run again, ask the lead), a tab of its own (`docked`), and a picture of the page while something of
//! the window's is over it (the page is drawn in the window here, so the window's own menus draw over it).

use std::cell::Cell;
use std::rc::Rc;

use althar_kit::engine::{self, Away};
use althar_kit::foundations::IconName;
use althar_kit::foundations::keys::{chord, keys, primary_down};
use althar_kit_browser::{
    CommentBox, CommentBoxProps, Docked, PageBox, PageEmpty, PageFrame, PageFrameProps, PageLine,
    PagePanel, PagePanelProps, PageViewportOption, Room,
};
use althar_web::addresses::{Refusal, is_local_host, shown_address};
use althar_web::beside::{Beside, Line, PageMove, PageState};
use althar_web::commenting::{PagePin, Pinned, Pointed, Pointing};
use althar_web::cookies::{CookieKeep, OwnerKind};
use althar_web::devices::{Rect, VIEWPORTS, Viewport, device_of, placed};
use althar_web::picked::{BoxRect, Picked};
use althar_words::words;
use gpui_kit::{
    App, AppContext, Bounds, Context, Entity, Focusable as _, IntoElement, Keystroke,
    ParentElement, Pixels, Render, SharedString, Styled, Subscription, Task, Window, canvas, div,
    px,
};

use crate::PageView;
use crate::waiting::{Place, Waiting};

/// What the pane asks of the window it is in.
pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// The line the window has over what the page says itself: how the run it shows stands.
pub struct Over {
    pub icon: IconName,
    pub words: SharedString,
    /// What can be done about it, in order.
    pub actions: Vec<(SharedString, Act)>,
    pub on_dismiss: Option<Act>,
}

/// The window's own line for a page as it stands now; none where the page's own holds.
pub type Overs = Rc<dyn Fn(Option<&PageState>, &App) -> Option<Over>>;

/// How the bar says a page's address, where the address itself doesn't say where it is.
pub type SaysAddress = Rc<dyn Fn(&PageState) -> Option<String>>;

/// Whether something holds of a page as it stands.
pub type Holds = Rc<dyn Fn(&PageState, &App) -> bool>;
/// Asks about a host.
pub type AsksOf = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Asks the lead to serve a page of this computer's that doesn't answer again.
#[derive(Clone)]
pub struct AskLead {
    /// Whether it may have served it: not where the page is one of the conversation's runs'.
    pub offers: Holds,
    /// Asks it, by the page's host.
    pub asks: AsksOf,
}

/// A comment made on the page, where it waits.
#[derive(Clone, Debug, PartialEq)]
pub struct PageComment {
    pub id: String,
    pub note: String,
    pub pin: PagePin,
    /// The element it is on, as the page had it, and what the page was laid out as.
    pub picked: Picked,
    pub viewport: Viewport,
}

/// How far from the page's top left a comment opens whose element the page no longer has.
const GONE_AT: f64 = 16.;

/// The comments the person makes on the page, as they wait to be sent.
pub trait PageComments {
    /// The number the next one has.
    fn next(&self) -> u32;
    /// Those on pages, by their numbers.
    fn all(&self) -> Vec<PageComment>;
    /// Keeps one: a new one, or one made before, written again.
    fn save(&self, id: Option<&str>, note: &str, pointed: &Pointed, cx: &mut App);
    fn remove(&self, id: &str);
    /// Which of them the page has as it is now.
    fn pinned(&self, pinned: &Pinned, viewport: &str);
    /// Tells `changed` each time they change, as long as what it gives is held.
    fn hears(&self, changed: Rc<dyn Fn()>) -> Box<dyn std::any::Any>;
}

/// What is being written over the page: a comment on an element pointed at.
struct Writing {
    pointed: Pointed,
    existing: Option<PageComment>,
    n: u32,
}

/// What a key does over the page rather than in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PageKey {
    Pointing(Pointing),
    /// The address, to type another.
    Address,
    Move(PageMove),
}

/// What `stroke` does over a page (pages.ts's `keys`); the page's own, or the window's, where none.
fn page_key(stroke: &Keystroke, pointing: bool) -> Option<PageKey> {
    let key = stroke.key.as_str();
    if pointing {
        let says = match key {
            "escape" => Some(Pointing::Stop),
            "up" => Some(Pointing::Widen),
            "down" => Some(Pointing::Narrow),
            "enter" => Some(Pointing::Take),
            _ => None,
        };
        if let Some(says) = says {
            return Some(PageKey::Pointing(says));
        }
    }
    let modifiers = &stroke.modifiers;
    let primary = primary_down(modifiers);
    let plain = primary && !modifiers.shift;
    let alt = modifiers.alt && !modifiers.platform && !modifiers.control;
    if plain && key.eq_ignore_ascii_case("l") {
        return Some(PageKey::Address);
    }
    let to = match key {
        "f5" => PageMove::Reload,
        "r" | "R" if plain => PageMove::Reload,
        "[" if primary => PageMove::Back,
        "left" if alt => PageMove::Back,
        "]" if primary => PageMove::Forward,
        "right" if alt => PageMove::Forward,
        _ => return None,
    };
    Some(PageKey::Move(to))
}

/// A page beside a conversation, with its bar.
pub struct PagePane {
    beside: Beside,
    owner: String,
    kind: OwnerKind,
    /// The page as drawn; none while it opens, and once it closed.
    page: Option<Entity<PageView>>,
    _watching: Option<Subscription>,
    /// It waits for the browser engine, which is fetched the first time a page opens; and what stands there meanwhile.
    fetching: bool,
    waiting: Waiting,
    /// The address last asked for, to open in the person's own browser where this one can't.
    asked: Option<SharedString>,
    /// Why the page asked for didn't open, and what asks for it again.
    unopened: Option<(SharedString, Act)>,
    /// The frame's size, as last laid out.
    room: Option<(f32, f32)>,
    /// The viewport and scale the page was last told.
    told: Option<(Viewport, f64)>,
    on_close: Option<Act>,
    on_change_keep: Option<Act>,
    overs: Option<Overs>,
    says_address: Option<SaysAddress>,
    ask_lead: Option<AskLead>,
    dock: Option<(Docked, Act)>,
    comments: Option<Rc<dyn PageComments>>,
    writing: Option<Writing>,
    /// Whether the address has the keys as it is next drawn.
    asks_address: Rc<Cell<bool>>,
    /// Hears the keys pressed while the page has them, before a shortcut of the app's menu would take one.
    _keys: Subscription,
    /// The pins last drawn: the page they are on, once loaded, and each by its number and element.
    drawn: Option<(String, Vec<PagePin>)>,
    _heard: Option<(Box<dyn std::any::Any>, Task<()>)>,
}

/// Where the page is in its frame at a device's size, and how much smaller it is drawn; `None` for the frame's own.
pub fn device_box(room: (f32, f32), viewport: Viewport) -> Option<(PageBox, f64)> {
    device_of(viewport)?;
    let (rect, scale) = placed(
        Rect {
            x: 0.0,
            y: 0.0,
            width: f64::from(room.0),
            height: f64::from(room.1),
        },
        viewport,
    );
    Some((
        PageBox {
            x: rect.x as f32,
            y: rect.y as f32,
            width: rect.width as f32,
            height: rect.height as f32,
        },
        scale,
    ))
}

/// The address a bar shows at rest, and in full to edit.
pub fn bar_address(state: Option<&PageState>) -> (String, String) {
    match state {
        None => (String::new(), String::new()),
        Some(state) => (shown_address(&state.address), state.address.clone()),
    }
}

/// The sizes the Viewport menu offers, in the words the window says them.
pub fn viewport_options() -> Vec<PageViewportOption> {
    let said = &words().app.projects.page_view;
    VIEWPORTS
        .iter()
        .map(|viewport| {
            let label = match viewport {
                Viewport::Fit => said.viewports.fit,
                Viewport::Desktop => said.viewports.desktop,
                Viewport::Laptop => said.viewports.laptop,
                Viewport::Tablet => said.viewports.tablet,
                Viewport::Phone => said.viewports.phone,
            };
            PageViewportOption {
                value: viewport.as_str().into(),
                label: label.into(),
                hint: device_of(*viewport)
                    .map(|device| said.sized(device.width, device.height).into()),
            }
        })
        .collect()
}

/// How long the page's cookies are kept, in the words that follow "Cookies kept".
pub fn keep_words(keep: CookieKeep, kind: OwnerKind) -> &'static str {
    let said = &words().app.projects.page_view;
    match (keep, kind) {
        (CookieKeep::Task, OwnerKind::Project) => said.keeps_project,
        (CookieKeep::Page, _) => said.keeps.page,
        (CookieKeep::Quit, _) => said.keeps.quit,
        (CookieKeep::Task, _) => said.keeps.task,
        (CookieKeep::Site, _) => said.keeps.site,
    }
}

/// What a permission a page asked for is called, as the main process said it (`words.main.app.pagePermissions`).
fn permission_words(asked: &str) -> &str {
    let said = &words().main.app.page_permissions;
    match asked {
        "camera" => said.camera,
        "microphone" => said.microphone,
        "camera and microphone" => said.camera_and_microphone,
        "location" => said.location,
        "notifications" => said.notifications,
        "clipboard" => said.clipboard,
        "MIDI devices" => said.midi_devices,
        "screen" => said.screen,
        other => other,
    }
}

/// That the page of a run on a worker is still loading, with how many files have come; none of any other, or before enough
/// have to say so.
fn loading_words(state: &PageState) -> Option<String> {
    let files = (state.preview_files).filter(|&files| state.loading && files >= 10)?;
    Some(words().app.projects.page_view.preview_loading(files as f64))
}

/// The line under the bar, in words: its icon, what it says, and whether the person can take it away.
pub fn line_words(line: &Line) -> (IconName, String, bool) {
    let said = &words().app.projects.page_view;
    match line {
        Line::Refused(refusal) => (
            IconName::Stop,
            match refusal {
                Refusal::File => said.refused.file,
                Refusal::Scheme => said.refused.scheme,
                Refusal::Address => said.refused.address,
            }
            .to_owned(),
            true,
        ),
        Line::SignIn(service) => (IconName::External, said.sign_in(service.as_str()), true),
        Line::Asked { asked, host } => (
            IconName::Session,
            said.asked(host, permission_words(asked)),
            true,
        ),
        Line::Download { name, .. } => (IconName::Download, said.download(name), true),
        Line::Failed { host } => (IconName::Offline, said.failed(host), true),
        Line::Preview => (IconName::Offline, said.preview_failed.to_owned(), true),
        Line::Gone => (IconName::Stop, said.gone.to_owned(), false),
    }
}

impl PagePane {
    /// The pane for `owner`'s page (a task's or a project's), which shows as soon as there is one.
    pub fn new(beside: Beside, owner: String, kind: OwnerKind, cx: &mut Context<Self>) -> Self {
        // The engine is one for every page: its scene moves with it.
        engine::follow(cx);
        let me = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            let taken = me.update(cx, |pane, cx| {
                let page = pane.page.as_ref();
                page.is_some_and(|page| page.focus_handle(cx).is_focused(window))
                    && pane.key(&event.keystroke, cx)
            });
            if taken.unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        let mut pane = Self {
            beside,
            owner,
            kind,
            page: None,
            _watching: None,
            fetching: false,
            waiting: Waiting::default(),
            asked: None,
            unopened: None,
            room: None,
            told: None,
            on_close: None,
            on_change_keep: None,
            overs: None,
            says_address: None,
            ask_lead: None,
            dock: None,
            comments: None,
            writing: None,
            asks_address: Rc::default(),
            _keys: keys,
            drawn: None,
            _heard: None,
        };
        pane.watch(cx);
        pane
    }

    /// What the window does as the person closes the page (the pane goes from beside the conversation).
    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(on));
        self
    }

    /// The comments made on it, and where they wait.
    pub fn commented(mut self, comments: Rc<dyn PageComments>, cx: &mut Context<Self>) -> Self {
        let (tell, told) = async_channel::unbounded();
        let hearing = comments.hears(Rc::new(move || {
            let _ = tell.try_send(());
        }));
        let heard = cx.spawn(async move |this, cx| {
            while told.recv().await.is_ok() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        });
        self._heard = Some((hearing, heard));
        self.comments = Some(comments);
        self
    }

    /// Points at the page to comment on what the person presses, its keys the page's from there; stops, where they are
    /// pointing at it.
    pub fn point(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.state().filter(|state| !state.address.is_empty()) else {
            return;
        };
        if self.comments.is_none() {
            return;
        }
        let (beside, owner) = (self.beside.clone(), self.owner.clone());
        if state.pointing {
            let stopping = async move { beside.person_stop_pointing(&owner) };
            cx.background_executor().spawn(stopping).detach();
            return;
        }
        if let Some(page) = &self.page {
            window.focus(&page.focus_handle(cx), cx);
        }
        let holding = beside.holds(&owner);
        let pointing = cx
            .background_executor()
            .spawn(async move { beside.person_points_with(&owner, holding) });
        cx.spawn(async move |this, cx| {
            let pointed = pointing.await;
            let _ = this.update(cx, |this, cx| {
                if let (Some(pointed), Some(comments)) = (pointed, &this.comments) {
                    this.writing = Some(Writing {
                        n: comments.next(),
                        existing: None,
                        pointed,
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens a comment made before again, on its element, the page laid out as it was then; at the page's top where that no
    /// longer has it, to change or remove.
    pub fn reopen(&mut self, id: &str, cx: &mut Context<Self>) {
        let all = self.comments.as_ref().map(|comments| comments.all());
        let Some(comment) = all.into_iter().flatten().find(|one| one.id == id) else {
            return;
        };
        let (beside, owner, pin) = (self.beside.clone(), self.owner.clone(), comment.pin.clone());
        let viewport = comment.viewport;
        let laid = (self.beside.state(&self.owner)).map(|state| state.viewport);
        let scale = (laid != Some(viewport)).then(|| self.scale_of(viewport));
        if let Some(scale) = scale {
            self.told = Some((viewport, scale));
        }
        let finding = cx.background_executor().spawn(async move {
            if let Some(scale) = scale {
                beside.set_viewport(&owner, viewport, scale);
            }
            beside.person_find(&owner, &pin.selector, &pin.address)
        });
        cx.spawn(async move |this, cx| {
            let found = finding.await;
            let _ = this.update(cx, |this, cx| {
                let pointed = found.unwrap_or_else(|| Pointed {
                    picked: comment.picked.clone(),
                    at: BoxRect {
                        x: GONE_AT,
                        y: GONE_AT,
                        width: 0.,
                        height: 0.,
                    },
                    crop: None,
                    address: comment.pin.address.clone(),
                    viewport: comment.viewport,
                });
                this.writing = Some(Writing {
                    n: comment.pin.n,
                    existing: Some(comment),
                    pointed,
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Draws the comments' pins on the page as it is once loaded, and hears which it no longer has.
    fn pin(&mut self, state: Option<&PageState>, cx: &mut Context<Self>) {
        let (Some(comments), Some(state)) = (&self.comments, state) else {
            return;
        };
        if state.loading {
            self.drawn = None;
            return;
        }
        let pins: Vec<PagePin> = comments.all().into_iter().map(|one| one.pin).collect();
        let now = (state.address.clone(), pins);
        if self.drawn.as_ref() == Some(&now) {
            return;
        }
        let pins = now.1.clone();
        self.drawn = Some(now);
        let (beside, owner, viewport) = (self.beside.clone(), self.owner.clone(), state.viewport);
        let pinning = cx
            .background_executor()
            .spawn(async move { beside.person_pins(&owner, &pins) });
        cx.spawn(async move |this, cx| {
            let pinned = pinning.await;
            let _ = this.update(cx, |this, _| {
                if let (Some(pinned), Some(comments)) = (pinned, &this.comments) {
                    comments.pinned(&pinned, viewport.as_str());
                }
            });
        })
        .detach();
    }

    /// The box the comment is written in, over the page beside its element.
    fn writing(&self, offset: (f32, f32), cx: &mut Context<Self>) -> Option<CommentBox> {
        let writing = self.writing.as_ref()?;
        let (width, height) = self.room?;
        let (at, picked) = (writing.pointed.at, &writing.pointed.picked);
        let this = cx.entity().downgrade();
        let (cancels, submits) = (this.clone(), this.clone());
        let mut written = CommentBox::new(
            SharedString::from(format!("page-comment-{}", writing.n)),
            CommentBoxProps {
                at: PageBox {
                    x: offset.0 + at.x as f32,
                    y: offset.1 + at.y as f32,
                    width: at.width as f32,
                    height: at.height as f32,
                },
                room: Room { width, height },
                n: writing.n,
                element: picked.label.clone().into(),
                size: (words().app.projects.page_view)
                    .sized(picked.rect.width, picked.rect.height)
                    .into(),
                default_value: (writing.existing.as_ref())
                    .map(|one| one.note.clone())
                    .unwrap_or_default(),
                existing: writing.existing.is_some(),
            },
        )
        .on_submit(move |note, _, cx| {
            let _ = submits.update(cx, |this, cx| {
                if let (Some(done), Some(comments)) = (this.writing.take(), &this.comments) {
                    let id = done.existing.as_ref().map(|one| one.id.as_str());
                    comments.save(id, &note, &done.pointed, cx);
                }
                cx.notify();
            });
        })
        .on_cancel(move |_, cx| {
            let _ = cancels.update(cx, |this, cx| {
                this.writing = None;
                cx.notify();
            });
        });
        if writing.existing.is_some() {
            written = written.on_remove(move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    let gone = this.writing.take().and_then(|done| done.existing);
                    if let (Some(gone), Some(comments)) = (gone, &this.comments) {
                        comments.remove(&gone.id);
                    }
                    cx.notify();
                });
            });
        }
        Some(written)
    }

    /// Where it is, and moving it to a tab of its own, or back beside the conversation.
    pub fn docked(mut self, at: Docked, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.dock = Some((at, Rc::new(on)));
        self
    }

    /// Says its address in the bar as `says` has it, where that says one.
    pub fn says_address(mut self, says: SaysAddress) -> PagePane {
        self.says_address = Some(says);
        self
    }

    /// The window's own line, over what the page says.
    pub fn overs(mut self, overs: Overs) -> Self {
        self.overs = Some(overs);
        self
    }

    /// A page on this computer that doesn't answer offers asking the lead for it.
    pub fn on_ask_lead(mut self, ask: AskLead) -> Self {
        self.ask_lead = Some(ask);
        self
    }

    /// What opens where the person changes how long cookies are kept (Settings, Browser).
    pub fn on_change_keep(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_change_keep = Some(Rc::new(on));
        self
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// The page as drawn, once there is one.
    pub fn page(&self) -> Option<&Entity<PageView>> {
        self.page.as_ref()
    }

    /// How the owner's page stands, as the bar shows it.
    pub fn state(&self) -> Option<PageState> {
        self.beside.state(&self.owner)
    }

    /// The person asked for the page at `address`: whether the browser engine has to be fetched for it first.
    pub fn asks(&mut self, address: &str, fetching: bool, cx: &mut Context<Self>) {
        self.asked = Some(address.to_owned().into());
        self.set_fetching(fetching, cx);
    }

    /// Whether the browser engine is being fetched for the page, the first time one opens.
    pub fn set_fetching(&mut self, fetching: bool, cx: &mut Context<Self>) {
        self.fetching = fetching;
        cx.notify();
    }

    /// Says why the page asked for didn't open, with Try again, which does `again`; `None` as it is asked for.
    pub fn set_unopened(&mut self, unopened: Option<(SharedString, Act)>, cx: &mut Context<Self>) {
        self.unopened = unopened;
        cx.notify();
    }

    /// Draws the owner's page, where it has one now and the pane doesn't draw it yet: called as a page opens for it.
    pub fn watch(&mut self, cx: &mut Context<Self>) {
        let open = self.beside.page_of(&self.owner);
        let drawn = self.page.as_ref().and_then(|page| page.read(cx).page());
        if open == drawn && open.is_some() {
            return;
        }
        self.page = None;
        self._watching = None;
        self.told = None;
        if let Some((page, events)) = self.beside.watch(&self.owner) {
            let web = self.beside.web();
            let view = cx.new(|cx| PageView::watching(web, page, events, cx));
            self._watching = Some(cx.observe(&view, |_, _, cx| cx.notify()));
            self.page = Some(view);
            // One is here: why one before it wasn't is said no more.
            self.unopened = None;
        }
        cx.notify();
    }

    /// The frame was laid out at `bounds`: the page is told its viewport's scale where that changed.
    fn laid_out(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        let room = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        if self.room != Some(room) {
            self.room = Some(room);
            cx.notify();
        }
        let Some(state) = self.state() else { return };
        let scale = device_box(room, state.viewport).map_or(1.0, |(_, scale)| scale);
        self.tell(state.viewport, scale, cx);
    }

    /// How much smaller a page laid out at `viewport` is drawn, to fit its room.
    fn scale_of(&self, viewport: Viewport) -> f64 {
        self.room
            .and_then(|room| device_box(room, viewport))
            .map_or(1.0, |(_, scale)| scale)
    }

    /// Lays the page out at `viewport`, drawn `scale` smaller, off the window's thread: it asks the page's DevTools.
    fn tell(&mut self, viewport: Viewport, scale: f64, cx: &mut Context<Self>) {
        if self.told == Some((viewport, scale)) {
            return;
        }
        self.told = Some((viewport, scale));
        let (beside, owner) = (self.beside.clone(), self.owner.clone());
        cx.background_executor()
            .spawn(async move { beside.set_viewport(&owner, viewport, scale) })
            .detach();
    }

    /// A key pressed while the page has the keys: whether it is the pane's, and not the page's.
    fn key(&mut self, stroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let pointing = self.state().is_some_and(|state| state.pointing);
        match page_key(stroke, pointing) {
            Some(PageKey::Pointing(says)) => {
                let (beside, owner) = (self.beside.clone(), self.owner.clone());
                cx.background_executor()
                    .spawn(async move { beside.person_points(&owner, says) })
                    .detach();
            }
            Some(PageKey::Address) => {
                self.asks_address.set(true);
                cx.notify();
            }
            Some(PageKey::Move(to)) => self.go(to),
            None => return false,
        }
        true
    }

    fn go(&self, to: PageMove) {
        self.beside.person_move(&self.owner, to);
    }

    /// Sends the page to an address, as the window does.
    pub fn goes(&mut self, address: &str, cx: &mut Context<Self>) {
        self.navigate(address, cx);
    }

    /// An address the person typed: the page goes there, or its line says why not; a sign-in opens in their browser.
    fn navigate(&mut self, typed: &str, cx: &mut Context<Self>) {
        let (beside, owner) = (self.beside.clone(), self.owner.clone());
        let typed = typed.to_owned();
        // Off the window's thread: a page opened first may start the helper.
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { beside.person_open(&owner, &typed) })
                .await;
            let _ = this.update(cx, |this, cx| this.watch(cx));
        })
        .detach();
    }

    fn outside(&self, download: bool, cx: &mut Context<Self>) {
        if let Some(address) = self.beside.outside(&self.owner, download) {
            althar_kit::links::outside(&address, cx);
        }
    }

    fn clear(&self, cx: &mut Context<Self>) {
        let (beside, owner) = (self.beside.clone(), self.owner.clone());
        cx.background_executor()
            .spawn(async move {
                let _ = beside.clear(&owner);
            })
            .detach();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.beside.close(&self.owner);
        self.page = None;
        self._watching = None;
        cx.notify();
    }

    /// The line under the bar, as the renderer chose it: what the page says, else who is at work on it.
    fn line(&self, state: Option<&PageState>, cx: &mut Context<Self>) -> Option<PageLine> {
        let said = &words().app.projects.page_view;
        let this = cx.entity().downgrade();
        let act = move |act: fn(&mut PagePane, &mut Context<PagePane>)| {
            let this = this.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, act);
            }
        };
        let dismiss = act(|this, _| this.beside.dismiss(&this.owner));
        let reload = act(|this, _| this.go(PageMove::Reload));
        if let Some(over) = self.overs.as_ref().and_then(|overs| overs(state, cx)) {
            let mut line = PageLine::new("page-line", over.icon, over.words);
            for (label, on) in over.actions {
                line = line.action(label, move |window, cx| on(window, cx));
            }
            if let Some(on) = over.on_dismiss {
                line = line.on_dismiss(move |window, cx| on(window, cx));
            }
            return Some(line);
        }
        // Without its engine, the pane itself says why.
        let engine = |why: &SharedString| Away::said(why).is_some();
        if let Some((why, again)) = self.unopened.clone().filter(|(why, _)| !engine(why)) {
            let dismiss = act(|this, _| this.unopened = None);
            return Some(
                PageLine::new("page-line", IconName::Offline, why)
                    .action(said.try_again, move |window, cx| again(window, cx))
                    .on_dismiss(dismiss),
            );
        }
        let state = state?;
        let Some(line) = &state.line else {
            // A run on a worker can serve hundreds of files before its app draws anything.
            if let Some(loading) = loading_words(state) {
                return Some(PageLine::new("page-line", IconName::Reload, loading));
            }
            return state.working.then(|| {
                PageLine::new(
                    "page-line",
                    IconName::Agents,
                    match self.kind {
                        OwnerKind::Task => said.at_work_task,
                        OwnerKind::Project => said.at_work_project,
                    },
                )
            });
        };
        let (icon, text, dismissed) = line_words(line);
        let shown = PageLine::new("page-line", icon, text);
        let shown = match line {
            Line::Asked { .. } => {
                shown.action(said.outside, act(|this, cx| this.outside(false, cx)))
            }
            Line::Download { offered: true, .. } => shown.action(
                said.download_outside,
                act(|this, cx| this.outside(true, cx)),
            ),
            // A page on this computer the lead may have served, and is asked to again.
            Line::Failed { host } => {
                let shown = shown.action(said.reload, reload);
                let name = host
                    .rsplit_once(':')
                    .map_or(host.as_str(), |(name, _)| name);
                let ask = (self.ask_lead.as_ref())
                    .filter(|ask| is_local_host(name) && (ask.offers)(state, cx));
                match ask {
                    Some(ask) => {
                        let (asks, host) = (ask.asks.clone(), host.clone());
                        shown.action(said.ask_lead, move |window, cx| asks(&host, window, cx))
                    }
                    None => shown,
                }
            }
            Line::Preview | Line::Gone => shown.action(said.reload, reload),
            _ => shown,
        };
        Some(if dismissed {
            shown.on_dismiss(dismiss)
        } else {
            shown
        })
    }
}

impl Render for PagePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let said = &words().app.projects.page_view;
        let state = self.state();
        self.pin(state.as_ref(), cx);
        let (address, full) = bar_address(state.as_ref());
        let address = (self.says_address.as_ref().zip(state.as_ref()))
            .and_then(|(says, state)| says(state))
            .unwrap_or(address);
        let viewport = state.as_ref().map_or(Viewport::Fit, |state| state.viewport);
        let loaded = state
            .as_ref()
            .is_some_and(|state| !state.address.is_empty());
        let failed = self.unopened.clone();
        let scene = {
            let drawn = (self.page.as_ref()).is_some_and(|page| page.read(cx).drawn());
            let place = Place {
                waits: self.fetching && self.page.is_none(),
                shows: drawn || state.as_ref().is_some_and(|state| state.line.is_some()),
                failed: failed.as_ref().map(|(why, _)| why.as_ref()),
            };
            self.waiting.draw("page-engine", place, window, cx)
        };
        let scene = scene.map(|scene| {
            let scene = match failed {
                Some((_, again)) => scene.on_again(move |window, cx| again(window, cx)),
                None => scene,
            };
            match self.asked.clone() {
                Some(asked) => {
                    scene.on_outside(move |_, cx| althar_kit::links::outside(&asked, cx))
                }
                None => scene,
            }
        });
        let empty = !loaded
            && scene.is_none()
            && self.unopened.is_none()
            && state.as_ref().is_none_or(|state| state.line.is_none());
        let this = cx.entity().downgrade();
        let act = |act: fn(&mut PagePane, &mut Context<PagePane>)| {
            let this = this.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, act);
            }
        };
        let with = |act: fn(&mut PagePane, &str, &mut Context<PagePane>)| {
            let this = this.clone();
            move |value: SharedString, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| act(this, &value, cx));
            }
        };
        let mut panel = PagePanel::new(
            "page-panel",
            PagePanelProps {
                address: address.into(),
                full: full.into(),
                loading: state.as_ref().is_some_and(|state| state.loading),
                can_back: state.as_ref().is_some_and(|state| state.back),
                can_forward: state.as_ref().is_some_and(|state| state.forward),
                keep: keep_words(self.beside.keeps(), self.kind).into(),
                viewport: viewport.as_str().into(),
                viewports: viewport_options(),
                pointing: state.as_ref().is_some_and(|state| state.pointing),
                comment_key: Some(chord(&[keys().r#mod, keys().shift, "C"]).into()),
                docked: self.dock.as_ref().map(|(at, _)| *at),
                session_title: Some(
                    match self.kind {
                        OwnerKind::Task => said.task_session,
                        OwnerKind::Project => said.project_session,
                    }
                    .into(),
                ),
                session_apart: Some(
                    match self.kind {
                        OwnerKind::Task => said.task_apart,
                        OwnerKind::Project => said.project_apart,
                    }
                    .into(),
                ),
                beside_label: Some(
                    match self.kind {
                        OwnerKind::Task => said.beside_task,
                        OwnerKind::Project => said.beside_project,
                    }
                    .into(),
                ),
            },
        )
        .asks_address(self.asks_address.clone())
        .on_back(act(|this, _| this.go(PageMove::Back)))
        .on_forward(act(|this, _| this.go(PageMove::Forward)))
        .on_reload(act(|this, _| this.go(PageMove::Reload)))
        .on_stop(act(|this, _| this.go(PageMove::Stop)))
        .on_navigate(with(|this, typed, cx| this.navigate(typed, cx)))
        .on_clear(act(|this, cx| this.clear(cx)))
        .on_viewport(with(|this, value, cx| {
            let Some(viewport) = VIEWPORTS
                .iter()
                .copied()
                .find(|viewport| viewport.as_str() == value)
            else {
                return;
            };
            let scale = this.scale_of(viewport);
            this.tell(viewport, scale, cx);
            cx.notify();
        }))
        .on_close({
            let (this, closed) = (this.clone(), self.on_close.clone());
            move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.close(cx));
                if let Some(closed) = &closed {
                    closed(window, cx);
                }
            }
        });
        if let Some(change) = self.on_change_keep.clone() {
            panel = panel.on_change_keep(move |window, cx| change(window, cx));
        }
        if let Some((_, dock)) = self.dock.clone() {
            panel = panel.on_dock(move |window, cx| dock(window, cx));
        }
        if loaded {
            panel = panel.on_outside(act(|this, cx| this.outside(false, cx)));
            if self.comments.is_some() {
                let this = this.clone();
                panel = panel.on_comment(move |window, cx| {
                    let _ = this.update(cx, |this, cx| this.point(window, cx));
                });
            }
        }
        if let Some(line) = self.line(state.as_ref(), cx) {
            panel = panel.line(line);
        }

        // Where the page goes in the frame: all of it, or a device's box in its well.
        let device = self.room.and_then(|room| device_box(room, viewport));
        let mut frame = PageFrame::new(PageFrameProps {
            page: device.map(|(at, _)| at),
            still: None,
        });
        if empty {
            frame = frame.empty(PageEmpty::new().child(said.empty));
        }
        let measured = cx.entity().downgrade();
        let measure = canvas(
            move |bounds, _, cx| {
                let _ = measured.update(cx, |this, cx| this.laid_out(bounds, cx));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let page = self.page.clone().filter(|_| !empty).map(|page| {
            let place = div().absolute();
            match device {
                Some((at, _)) => place
                    .left(px(at.x))
                    .top(px(at.y))
                    .w(px(at.width))
                    .h(px(at.height)),
                None => place.inset_0(),
            }
            .child(page)
        });
        let writing = self.writing(device.map_or((0., 0.), |(at, _)| (at.x, at.y)), cx);
        panel.child(
            frame
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(measure)
                        .children(page)
                        .children(scene),
                )
                .children(writing),
        )
    }
}

#[cfg(test)]
mod tests {
    use althar_web::addresses::SignInService;

    use gpui_kit::OperatingSystem;

    use super::*;

    #[test]
    fn a_device_s_page_sits_in_the_frame_s_well_scaled_down_to_fit_and_the_frame_s_own_fills_it() {
        assert_eq!(device_box((1000.0, 652.0), Viewport::Fit), None);
        // A phone is taller than the frame: scaled to the well's height, centred across, a well's margin down.
        let (at, scale) = device_box((1000.0, 652.0), Viewport::Phone).unwrap();
        assert!((scale - 620.0 / 844.0).abs() < 1e-9, "{scale}");
        assert_eq!((at.y, at.height), (16.0, 620.0));
        assert_eq!(at.width, (390.0 * scale).round() as f32);
        assert_eq!(at.x, ((1000.0 - f64::from(at.width)) / 2.0).round() as f32);
        // A frame with room to spare draws the device at its own size, never larger.
        let (at, scale) = device_box((2000.0, 1400.0), Viewport::Laptop).unwrap();
        assert_eq!((scale, at.width, at.height), (1.0, 1280.0, 800.0));
    }

    #[test]
    fn the_bar_shows_an_address_without_what_goes_without_saying_and_edits_it_whole() {
        assert_eq!(bar_address(None), (String::new(), String::new()));
        let state = PageState {
            address: "https://www.example.com/a?b=1".into(),
            title: String::new(),
            loading: false,
            back: false,
            forward: false,
            viewport: Viewport::Fit,
            line: None,
            working: false,
            pointing: false,
            preview_files: None,
        };
        let (shown, full) = bar_address(Some(&state));
        assert_eq!(shown, shown_address("https://www.example.com/a?b=1"));
        assert_eq!(full, "https://www.example.com/a?b=1");
        // A run's on a worker counts its files as it loads, once there are enough to say so.
        let loading = |loading, files| {
            loading_words(&PageState {
                loading,
                preview_files: files,
                ..state.clone()
            })
        };
        let said = words().app.projects.page_view.preview_loading(120.0);
        assert_eq!(loading(true, Some(120)), Some(said));
        assert_eq!(loading(true, Some(9)), None);
        assert_eq!(loading(false, Some(120)), None);
        assert_eq!(loading(true, None), None);
    }

    #[test]
    fn the_viewport_menu_offers_every_size_with_a_device_s_measure() {
        let offered = viewport_options();
        let named: Vec<(&str, &str, Option<&str>)> = offered
            .iter()
            .map(|option| {
                (
                    option.value.as_ref(),
                    option.label.as_ref(),
                    option.hint.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            named,
            [
                ("fit", "Fit the panel", None),
                ("desktop", "Desktop", Some("1440 × 900")),
                ("laptop", "Laptop", Some("1280 × 800")),
                ("tablet", "Tablet", Some("820 × 1180")),
                ("phone", "Phone", Some("390 × 844")),
            ]
        );
    }

    #[test]
    fn cookies_are_kept_as_the_person_set_and_a_project_s_until_it_is_removed() {
        assert_eq!(
            keep_words(CookieKeep::Task, OwnerKind::Task),
            "until the task is done"
        );
        assert_eq!(
            keep_words(CookieKeep::Task, OwnerKind::Project),
            "until the project is removed"
        );
        assert_eq!(
            keep_words(CookieKeep::Page, OwnerKind::Project),
            "until the page closes"
        );
        assert_eq!(
            keep_words(CookieKeep::Quit, OwnerKind::Task),
            "until Althar quits"
        );
        assert_eq!(
            keep_words(CookieKeep::Site, OwnerKind::Task),
            "as long as each site asks"
        );
    }

    #[test]
    fn the_line_says_what_went_wrong_in_the_window_s_words() {
        let said = |line: Line| {
            let (_, words, dismissed) = line_words(&line);
            (words, dismissed)
        };
        assert_eq!(
            said(Line::Refused(Refusal::File)),
            ("Files on this computer don’t open here.".into(), true)
        );
        assert_eq!(
            said(Line::SignIn(SignInService::GitHub)),
            ("GitHub’s sign-in opened in your browser.".into(), true)
        );
        assert_eq!(
            said(Line::Asked {
                asked: "camera and microphone".into(),
                host: "meet.example".into()
            }),
            (
                "meet.example asked for the camera and microphone, which pages here don’t get."
                    .into(),
                true
            )
        );
        assert_eq!(
            said(Line::Asked {
                asked: "location".into(),
                host: String::new()
            }),
            (
                "The page asked for the location, which pages here don’t get.".into(),
                true
            )
        );
        assert_eq!(
            said(Line::Download {
                name: "report.pdf".into(),
                offered: true
            }),
            ("report.pdf wasn’t downloaded here.".into(), true)
        );
        assert_eq!(
            said(Line::Failed {
                host: "localhost:5173".into()
            }),
            ("localhost:5173 didn’t answer.".into(), true)
        );
        assert_eq!(
            said(Line::Preview),
            (
                "The preview couldn’t load a file it needs. Check the run’s output.".into(),
                true
            )
        );
        assert_eq!(said(Line::Gone), ("The page stopped.".into(), false));
    }

    #[test]
    fn over_a_page_the_keys_steer_the_pointing_and_the_page_and_the_rest_are_the_page_s() {
        let on = |typed: &str, pointing| {
            let stroke = Keystroke::parse_with_os(typed, OperatingSystem::Linux).unwrap();
            page_key(&stroke, pointing)
        };
        let said = |says| Some(PageKey::Pointing(says));
        assert_eq!(on("escape", true), said(Pointing::Stop));
        assert_eq!(on("up", true), said(Pointing::Widen));
        assert_eq!(on("down", true), said(Pointing::Narrow));
        assert_eq!(on("enter", true), said(Pointing::Take));
        for key in ["escape", "up", "down", "enter", "l", "r", "[", "left"] {
            assert_eq!(on(key, false), None, "{key}");
        }
        let with = |typed: &'static str| {
            let mut stroke = Keystroke::parse(typed).unwrap();
            let mac = cfg!(target_os = "macos");
            stroke.modifiers.platform = mac;
            stroke.modifiers.control = !mac;
            page_key(&stroke, false)
        };
        let to = |to| Some(PageKey::Move(to));
        assert_eq!(with("l"), Some(PageKey::Address));
        assert_eq!(with("shift-l"), None);
        assert_eq!(with("r"), to(PageMove::Reload));
        assert_eq!(with("shift-r"), None);
        assert_eq!(on("f5", false), to(PageMove::Reload));
        assert_eq!(with("["), to(PageMove::Back));
        assert_eq!(on("alt-left", false), to(PageMove::Back));
        assert_eq!(with("]"), to(PageMove::Forward));
        assert_eq!(on("alt-right", false), to(PageMove::Forward));
        // The window's own, left to it.
        assert_eq!(with("shift-c"), None);
        assert_eq!(with("shift-d"), None);
    }
}
