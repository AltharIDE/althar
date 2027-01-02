//! What the window shows instead of opening, each a page of its own with nothing else of Althar behind it:
//! `screens/OpenFailed` (it didn't start, or its first reads failed), `screens/ProfileInUse` (another Althar, or the
//! command line, has the person's profile open), `screens/ApiVersionMismatch` (its runtime serves another API version
//! than the window speaks) and `screens/DataNotMoved` (an update couldn't move the person's data to its new shape). Four
//! components of the web's in one module here, as they are one page with different words: the bar, the mark, what is so
//! and what the person can do.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    foundations::{IconName, Logo},
    observe::Observe as _,
    primitives::{Button, ButtonSize, ButtonVariant, Heading, HeadingLevel},
};
use althar_kit_chrome::title_bar::{TitleBar, TitleBarProps, TitleBarWindow};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};
use serde::Deserialize;

static OPEN_FAILED: Module = Module::new("screens/OpenFailed/OpenFailed.module.css");
static IN_USE: Module = Module::new("screens/ProfileInUse/ProfileInUse.module.css");
static MISMATCH: Module = Module::new("screens/ApiVersionMismatch/ApiVersionMismatch.module.css");
static NOT_MOVED: Module = Module::new("screens/DataNotMoved/DataNotMoved.module.css");

type Press = Rc<dyn Fn(&mut Window, &mut App)>;

fn sub(id: &ElementId, name: &'static str) -> ElementId {
    (id.clone(), name).into()
}

fn button(
    id: &ElementId,
    name: &'static str,
    label: SharedString,
    press: &Option<Press>,
) -> Button {
    let button = Button::new(sub(id, name), label);
    match press.clone() {
        Some(press) => button.on_click(move |_, window, cx| press(window, cx)),
        None => button,
    }
}

/// The page: its bar over its body, which `main` names itself by the page's title.
fn screen(
    styles: &'static Module,
    id: &ElementId,
    bar: TitleBarProps,
    window: Option<TitleBarWindow>,
    named: Option<SharedString>,
    held: El,
) -> El {
    let bar = TitleBar::new(sub(id, "bar"), bar);
    let bar = match window {
        Some(window) => bar.window(window),
        None => bar,
    };
    let mut main = div().id(sub(id, "main")).role(Role::Main);
    if let Some(named) = named {
        main = main.aria_label(named);
    }
    el(styles, "screen").element(bar.into_any_element()).child(
        el(styles, "body")
            .tag("main")
            .on(main)
            .observed()
            .child(held),
    )
}

fn mark(styles: &'static Module) -> El {
    el(styles, "mark").tag("svg").styling(Logo::new().size(28.))
}

fn title(styles: &'static Module, id: &ElementId, said: SharedString) -> El {
    el(styles, "title")
        .tag("h1")
        .styling(Heading::new(sub(id, "title"), HeadingLevel::H1, said))
}

fn line(styles: &'static Module, class: &'static str, said: impl Into<SharedString>) -> El {
    el(styles, class).tag("p").text(said.into())
}

/// What is so, said at once (`role="alert"`), named by nothing.
fn said(styles: &'static Module, id: &ElementId, class: &'static str) -> El {
    el(styles, class)
        .on(div().id(sub(id, "said")).role(Role::Alert))
        .finish(|said| {
            said.aria(Aria {
                live: Some(Live::Assertive),
                ..Aria::default()
            })
            .observe()
            .into_any_element()
        })
}

/// The window couldn't open: why, and trying again.
#[derive(IntoElement)]
pub struct OpenFailed {
    id: ElementId,
    reason: SharedString,
    bar: TitleBarProps,
    window: Option<TitleBarWindow>,
    on_retry: Option<Press>,
}

impl OpenFailed {
    pub fn new(id: impl Into<ElementId>, reason: impl Into<SharedString>) -> OpenFailed {
        OpenFailed {
            id: id.into(),
            reason: reason.into(),
            bar: TitleBarProps::default(),
            window: None,
            on_retry: None,
        }
    }

    pub fn on_retry(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> OpenFailed {
        self.on_retry = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for OpenFailed {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (t, id) = (words().kit.screens.open_failed, self.id);
        let held = said(&OPEN_FAILED, &id, "box")
            .child(mark(&OPEN_FAILED))
            .child(title(&OPEN_FAILED, &id, t.title.into()))
            .child(line(&OPEN_FAILED, "reason", self.reason))
            .element(button(&id, "retry", t.retry.into(), &self.on_retry).into_any_element());
        screen(&OPEN_FAILED, &id, self.bar, self.window, None, held)
    }
}

/// A screen that couldn't be drawn, twice in a row: Home is the way on. The native app's own, as `ProfileInUse` is laid out.
#[derive(IntoElement)]
pub struct Broke {
    id: ElementId,
    bar: TitleBarProps,
    window: Option<TitleBarWindow>,
    on_home: Option<Press>,
}

impl Broke {
    pub fn new(id: impl Into<ElementId>) -> Broke {
        Broke {
            id: id.into(),
            bar: TitleBarProps::default(),
            window: None,
            on_home: None,
        }
    }

    pub fn on_home(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Broke {
        self.on_home = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for Broke {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (t, id) = (words().main.app.window, self.id);
        let held = el(&IN_USE, "page")
            .child(mark(&IN_USE))
            .child(
                said(&IN_USE, &id, "said")
                    .child(title(&IN_USE, &id, t.broke_title.into()))
                    .child(line(&IN_USE, "text", t.broke)),
            )
            .element(button(&id, "home", t.home.into(), &self.on_home).into_any_element());
        let named = Some(t.broke_title.into());
        screen(&IN_USE, &id, self.bar, self.window, named, held)
    }
}

/// Another Althar, or the command line, has the profile open: closing it puts it right.
#[derive(IntoElement)]
pub struct ProfileInUse {
    id: ElementId,
    reason: SharedString,
    bar: TitleBarProps,
    window: Option<TitleBarWindow>,
    on_try_again: Option<Press>,
}

impl ProfileInUse {
    /// `reason`: what the runtime said, as the person reads it.
    pub fn new(id: impl Into<ElementId>, reason: impl Into<SharedString>) -> ProfileInUse {
        ProfileInUse {
            id: id.into(),
            reason: reason.into(),
            bar: TitleBarProps::default(),
            window: None,
            on_try_again: None,
        }
    }

    /// Tries to open the profile again.
    pub fn on_try_again(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ProfileInUse {
        self.on_try_again = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for ProfileInUse {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (t, id) = (words().kit.screens.profile_in_use, self.id);
        let held = el(&IN_USE, "page")
            .child(mark(&IN_USE))
            .child(
                said(&IN_USE, &id, "said")
                    .child(title(&IN_USE, &id, t.title.into()))
                    .child(line(&IN_USE, "text", self.reason))
                    .child(line(&IN_USE, "text", t.later)),
            )
            .element(button(&id, "retry", t.retry.into(), &self.on_try_again).into_any_element());
        let named = Some(t.title.into());
        screen(&IN_USE, &id, self.bar, self.window, named, held)
    }
}

/// The window and its runtime speak different versions of the API: both named, and what puts it right.
#[derive(IntoElement)]
pub struct ApiVersionMismatch {
    id: ElementId,
    window_version: Option<i64>,
    runtime_version: i64,
    bar: TitleBarProps,
    window: Option<TitleBarWindow>,
    on_try_again: Option<Press>,
    on_quit: Option<Press>,
}

impl ApiVersionMismatch {
    /// `window_version`: the one the window speaks; none where the runtime was told none.
    pub fn new(
        id: impl Into<ElementId>,
        window_version: Option<i64>,
        runtime_version: i64,
    ) -> ApiVersionMismatch {
        ApiVersionMismatch {
            id: id.into(),
            window_version,
            runtime_version,
            bar: TitleBarProps::default(),
            window: None,
            on_try_again: None,
            on_quit: None,
        }
    }

    /// Opens the window again.
    pub fn on_try_again(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ApiVersionMismatch {
        self.on_try_again = Some(Rc::new(on));
        self
    }

    /// Quits Althar, its runtime too: what puts it right, since the window opened again meets the same runtime. With it,
    /// Quit comes first.
    pub fn on_quit(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ApiVersionMismatch {
        self.on_quit = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for ApiVersionMismatch {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (t, id) = (words().kit.screens.api_version_mismatch, self.id);
        let versions = t.versions(
            self.window_version.map(|version| version as f64),
            self.runtime_version as f64,
        );
        let quits = self.on_quit.is_some();
        let retry = button(&id, "retry", t.retry.into(), &self.on_try_again);
        let retry = retry.variant(match quits {
            true => ButtonVariant::Quiet,
            false => ButtonVariant::Default,
        });
        let held = el(&MISMATCH, "page")
            .child(mark(&MISMATCH))
            .child(
                said(&MISMATCH, &id, "said")
                    .child(title(&MISMATCH, &id, t.title.into()))
                    .child(line(&MISMATCH, "text", versions))
                    .child(line(&MISMATCH, "text", t.later)),
            )
            .child(
                el(&MISMATCH, "actions")
                    .when(quits, |actions| {
                        actions.element(
                            button(&id, "quit", t.quit.into(), &self.on_quit).into_any_element(),
                        )
                    })
                    .element(retry.into_any_element()),
            );
        let named = Some(t.title.into());
        screen(&MISMATCH, &id, self.bar, self.window, named, held)
    }
}

/// What of the update stopped: a migration, or the copy made before it, so nothing was moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StoppedAt {
    Moving,
    Copying,
    /// Neither: a newer Althar moved it on already, and this one can't read it.
    Newer,
}

/// An update couldn't move the person's data to its new shape: it is safe, where the copy from before the update is, what
/// stopped it, and a way to report it.
#[derive(IntoElement)]
pub struct DataNotMoved {
    id: ElementId,
    stopped: StoppedAt,
    reason: SharedString,
    backup: Option<SharedString>,
    /// `text.show`: the system's own file manager, named.
    show: Option<SharedString>,
    bar: TitleBarProps,
    window: Option<TitleBarWindow>,
    /// With `Newer`, the version that opened the data last, where that is known.
    version: Option<SharedString>,
    on_get: Option<Press>,
    on_show_backup: Option<Press>,
    on_report: Option<Press>,
}

impl DataNotMoved {
    /// `backup`: where the copy from before the update is, as the person knows the place; none where none was made.
    /// `reason`: what went wrong, as it was said.
    pub fn new(
        id: impl Into<ElementId>,
        stopped: StoppedAt,
        backup: Option<SharedString>,
        reason: impl Into<SharedString>,
    ) -> DataNotMoved {
        DataNotMoved {
            id: id.into(),
            stopped,
            reason: reason.into(),
            backup,
            show: None,
            bar: TitleBarProps::default(),
            window: None,
            version: None,
            on_get: None,
            on_show_backup: None,
            on_report: None,
        }
    }

    pub fn show(mut self, show: impl Into<SharedString>) -> DataNotMoved {
        self.show = Some(show.into());
        self
    }

    /// With `Newer`, the version that opened the data last.
    pub fn version(mut self, version: Option<SharedString>) -> DataNotMoved {
        self.version = version;
        self
    }

    /// With `Newer`, goes to where that version is downloaded from.
    pub fn on_get(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> DataNotMoved {
        self.on_get = Some(Rc::new(on));
        self
    }

    /// Shows the copy in the system's file manager. Without it, the page only says where it is.
    pub fn on_show_backup(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> DataNotMoved {
        self.on_show_backup = Some(Rc::new(on));
        self
    }

    /// Reports the problem. Without it, nothing offers to.
    pub fn on_report(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> DataNotMoved {
        self.on_report = Some(Rc::new(on));
        self
    }
}

/// A part under a rule, a region named by its small heading.
fn part(id: &ElementId, name: &'static str, label: &'static str) -> El {
    el(&NOT_MOVED, "part")
        .tag("section")
        .on(div().id(sub(id, name)).role(Role::Region).aria_label(label))
        .observed()
        .child(el(&NOT_MOVED, "label").tag("h2").styling(Heading::new(
            (sub(id, name), "label"),
            HeadingLevel::H2,
            label,
        )))
}

impl RenderOnce for DataNotMoved {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (t, id) = (words().kit.screens.data_not_moved, self.id);
        let (newer, version) = (self.stopped == StoppedAt::Newer, self.version.as_deref());
        let safe: SharedString = match (self.stopped, &self.backup) {
            (StoppedAt::Newer, _) => t.older.said(version).into(),
            (StoppedAt::Copying, _) => t.not_copied.into(),
            (StoppedAt::Moving, None) => t.untouched.into(),
            (StoppedAt::Moving, Some(_)) => t.copied.into(),
        };
        let heading = if newer { t.older.title } else { t.title };
        let copy = self.backup.map(|backup| {
            let show = self.show.unwrap_or(t.show.into());
            part(&id, "copy", t.copy)
                .child(line(&NOT_MOVED, "path", backup))
                .when(self.on_show_backup.is_some(), |part| {
                    part.child(
                        el(&NOT_MOVED, "show").styling(
                            button(&id, "show", show, &self.on_show_backup)
                                .size(ButtonSize::Small)
                                .icon(IconName::Folder),
                        ),
                    )
                })
        });
        let get = (newer && self.on_get.is_some()).then(|| {
            let get = t.older.get(version).into();
            el(&NOT_MOVED, "report").styling(button(&id, "get", get, &self.on_get))
        });
        let report = (!newer && self.on_report.is_some()).then(|| {
            el(&NOT_MOVED, "report").styling(button(
                &id,
                "report",
                t.report.into(),
                &self.on_report,
            ))
        });
        let held = el(&NOT_MOVED, "page")
            .child(mark(&NOT_MOVED))
            .child(
                said(&NOT_MOVED, &id, "said")
                    .child(title(&NOT_MOVED, &id, heading.into()))
                    .child(line(&NOT_MOVED, "safe", safe)),
            )
            .when_some(copy, |page, copy| page.child(copy))
            .when(!newer, |page| {
                page.child(part(&id, "stopped", t.stopped_by).child(line(
                    &NOT_MOVED,
                    "reason",
                    self.reason,
                )))
            })
            .when_some(get, |page, get| page.child(get))
            .when_some(report, |page, report| page.child(report));
        let named = Some(heading.into());
        screen(&NOT_MOVED, &id, self.bar, self.window, named, held)
    }
}

/// The window's own bar on each, as every page of the window has it.
macro_rules! dressed {
    ($($screen:ident)+) => {$(
        impl $screen {
            pub fn bar(mut self, bar: TitleBarProps) -> $screen {
                self.bar = bar;
                self
            }

            pub fn window(mut self, window: TitleBarWindow) -> $screen {
                self.window = Some(window);
                self
            }
        }
    )+};
}

dressed!(Broke OpenFailed ProfileInUse ApiVersionMismatch DataNotMoved);
