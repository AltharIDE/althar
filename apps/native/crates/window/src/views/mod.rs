//! The window's views: the window, which keeps the screens and moves between them (`window`), and each screen, which
//! reads its model from the store as it moves and draws it. Home and a project's board are their features' own, on
//! the kit (`features::home::view`, `features::project::screen` with `features::board::screen` in it); the rest are on plain GPUI elements, the tokens'
//! colours and the words' words, until the kit's components take their place.

pub mod around;
pub mod brands;
pub mod chrome;
pub mod frame;
pub mod live;
pub mod parts;
pub mod settling;
pub mod style;
pub mod window;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{
    App, Context, Div, FocusHandle, InteractiveElement, MouseButton, Role, SharedString, Stateful,
    StatefulInteractiveElement, Subscription, Window, div,
};

use crate::host::Hosted;
use crate::navigation::Place;

pub use crate::features::board::screen::BoardScreen;
pub use crate::features::home::view::HomeScreen;
pub use crate::features::new_project::view::NewProjectScreen;
pub use crate::features::project::screen::ProjectScreen;
pub use crate::features::settings::page::{SettingsScreen, SettingsState};
pub use crate::features::task::screen::TaskScreen;
pub use chrome::WindowChrome;
pub use frame::Frame;
pub use live::{Holds, Live, scope};
#[cfg(feature = "test-hooks")]
pub use window::DRAWN;
pub use window::{Ask, Screen, WindowView};

/// Puts in place what the window's views draw with: the kit's fonts and theme. Once, as the app starts.
pub fn init(cx: &mut App) {
    althar_kit::init(cx);
    crate::styles::register();
}

/// What a screen tells the window: where to go, and how the person reaches for a place before they get there, for
/// its read ahead (the renderer's `data/intent.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum Going {
    To(Place),
    /// To a place, while the person is still on the one it was asked from.
    Back {
        from: Place,
        to: Place,
    },
    /// The pointer comes to rest on what opens a place, or on nothing that does.
    Rests(Option<Place>),
    /// The pointer presses on what opens a place: its click is on its way.
    Pressed(Place),
    /// The keys' focus comes to what opens a place.
    Focused(Place),
    /// The keys' focus leaves what opens a place.
    FocusLeft(Place),
    /// A workspace's Home lets go of the chat it had open.
    LeaveHomeChat(String),
    /// A project's tab closes.
    CloseTab(Place),
    /// A press on the window's bar.
    Bar(Bar),
    /// Althar's settings, on a section or the one their tab was last on.
    OpenSettings(Option<String>),
    /// Settings › Computers with one opened out: the workspace, or a worker by its id; none for all of them.
    OpenComputer(Option<String>),
    /// Settings › Computers with Add a worker open.
    AddWorker,
    /// An agent's page in Settings with its sign-in started: the account's, where one is named.
    SignIn {
        agent: String,
        account: Option<String>,
    },
    /// Settings › Your account with its sign-in started, as the window's bar asks.
    SignInToAlthar,
    /// An agent's page in Settings, where it is installed.
    OpenAgent(String),
    /// The plans' peek, from the finder.
    Usage,
    /// The load meter's peek, from what else says how this computer's agents stand.
    Load,
    /// The workspaces' menu opened or shut.
    Workspaces(bool),
    /// Why the window couldn't go to a workspace: said in the menu, opened again.
    WorkspacesProblem(String),
    /// Pair a phone with the window's workspace.
    PairPhone,
    /// Report a problem, about what asks for it.
    Report(crate::features::report::words::About),
    /// Dictation, from the finder, as its shortcut starts it.
    Dictate,
    /// Chooses where dictation said from anywhere goes.
    PlaceDictation,
}

/// What is pressed on the window's bar, of its tabs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bar {
    /// A tab: a project's, or the home's (none).
    Select(Option<String>),
    CloseHome,
    /// A project's tab moved before another's, or to the end.
    Reorder {
        id: String,
        before: Option<String>,
    },
    /// A project without a tab, from the bar's menu.
    Open(String),
    /// The settings' tab closes; where it had the window, the first project's has it, else the home's.
    CloseSettings,
    /// Althar's own page: what's new, and what's coming next.
    Althar,
    /// Its tab closes; where it had the window, the first project's has it, else the home's.
    CloseAlthar,
    /// A new project, in a tab of its own: the one being made, or one started now, with the folders dropped for it.
    NewProject(Vec<PathBuf>),
    /// A new project, begun from a workspace's welcome: with the way chosen, or a repository's address pasted.
    NewFrom(NewStart),
    /// Its tab closes: nothing is made.
    CloseNew,
    /// It was made, by its id: its tab becomes the project's.
    Made(Place),
}

/// Where a new project begins, asked from a workspace's welcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewStart {
    Way(crate::features::new_project::draft::Way),
    /// A repository's address, chosen to clone.
    Pasted(String),
    /// A folder of its workspace's computer, by its path: a WSL one picked on this PC, in its distro's window.
    Folder(String),
}

/// The window's way, as its screens have it: asked from inside a screen's own update, it moves once that is over.
#[derive(Clone)]
pub struct Goes(Rc<Way>);

/// The window going where it is asked.
type Way = dyn Fn(Going, &mut App);

impl Goes {
    pub fn new(goes: impl Fn(Going, &mut App) + 'static) -> Goes {
        Goes(Rc::new(goes))
    }

    pub fn tell(&self, going: Going, cx: &mut App) {
        let goes = self.0.clone();
        cx.defer(move |cx| goes(going, cx));
    }

    pub fn go(&self, place: Place, cx: &mut App) {
        self.tell(Going::To(place), cx);
    }

    /// The way for a view model, which has no app at hand: it may tell while the app is being changed or its window drawn,
    /// where changing the app again would end it, so it is told once that is over.
    pub fn later(&self, cx: &App) -> impl Fn(Going) + 'static {
        let (goes, cx) = (self.clone(), cx.to_async());
        move |going| {
            let goes = goes.clone();
            cx.spawn(async move |cx| cx.update(|cx| goes.tell(going, cx)))
                .detach();
        }
    }
}

/// What opens a place on a screen, each with a focus of its own: the keys reach it (Tab, then Enter), and the window
/// hears the focus come to it and leave, as it hears the pointer rest on it and press it.
#[derive(Default)]
pub struct Openers {
    each: HashMap<String, Opener>,
}

struct Opener {
    focus: FocusHandle,
    _came: Subscription,
    _left: Subscription,
}

impl Openers {
    /// The focus of what opens `place`, by `id`, made the first time it is drawn.
    pub fn focus<V: 'static>(
        &mut self,
        id: &str,
        place: &Place,
        goes: &Goes,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> FocusHandle {
        if let Some(opener) = self.each.get(id) {
            return opener.focus.clone();
        }
        let focus = cx.focus_handle();
        let (came_to, came) = (place.clone(), goes.clone());
        let (left_from, left) = (place.clone(), goes.clone());
        let opener = Opener {
            _came: cx.on_focus(&focus, window, move |_, _, cx| {
                came.tell(Going::Focused(came_to.clone()), cx)
            }),
            _left: cx.on_blur(&focus, window, move |_, _, cx| {
                left.tell(Going::FocusLeft(left_from.clone()), cx)
            }),
            focus: focus.clone(),
        };
        self.each.insert(id.to_owned(), opener);
        focus
    }

    /// Lets go of what no longer opens anything here.
    pub fn keep_only(&mut self, ids: &[&str]) {
        self.each.retain(|id, _| ids.contains(&id.as_str()));
    }
}

/// What opens a place: goes there on a click, or Enter once the keys' focus is on it, and is read ahead as the person
/// reaches for it, by the pointer resting on it or pressing it, or the keys' focus coming to it.
pub fn opener(
    id: String,
    label: String,
    place: Place,
    goes: &Goes,
    focus: &FocusHandle,
) -> Stateful<Div> {
    let (to, going) = (place.clone(), goes.clone());
    let (rests_on, resting) = (place.clone(), goes.clone());
    let (pressed_on, pressing) = (place, goes.clone());
    div()
        .id(SharedString::from(id))
        .role(Role::Link)
        .aria_label(SharedString::from(label))
        .track_focus(&focus.clone().tab_index(0).tab_stop(true))
        .on_click(move |_, _, cx| going.go(to.clone(), cx))
        .on_hover(move |rests, _, cx| {
            resting.tell(Going::Rests(rests.then(|| rests_on.clone())), cx)
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            pressing.tell(Going::Pressed(pressed_on.clone()), cx)
        })
}

/// The app's host, for a part drawn deep in a screen that asks it something (a composer, of a file dropped on it).
struct KeptHost(Hosted);

impl gpui_kit::Global for KeptHost {}

/// Keeps the app's host as a window has it for its parts, as the window is drawn, and as it is pressed: windows on
/// other workspaces have less of this computer's, and several may show at once.
pub(crate) fn keep_host(host: Hosted, cx: &mut gpui_kit::App) {
    host.draws(cx);
    cx.set_global(KeptHost(host));
}

/// The app's host; one that can do nothing where no window was made.
pub fn host(cx: &gpui_kit::App) -> Hosted {
    cx.try_global::<KeptHost>().map_or_else(
        || Rc::new(crate::host::FakeHost::default()) as Hosted,
        |kept| kept.0.clone(),
    )
}

/// Whether a key is another's: a field's being typed in, or what is open over the page's, which Escape closes first. A
/// screen's keys leave it alone.
pub fn taken(window: &gpui_kit::Window, cx: &gpui_kit::App) -> bool {
    althar_kit::primitives::overlaid(window, cx) || typed(window)
}

/// Whether a key is a field's being typed in, or was taken already. What only looks at the page, as a peek the pointer opened
/// over a name, keeps no key by this.
pub fn typed(window: &gpui_kit::Window) -> bool {
    window.default_prevented()
        || window
            .context_stack()
            .iter()
            // A terminal's keys are its shell's, and an answer's its card's: the web's is an `input` too.
            .any(|context| {
                context.contains("Input")
                    || context.contains("AltharTerminal")
                    || context.contains(althar_kit_thread::CHOICE)
            })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    fn a_way_told_while_the_app_is_being_changed_goes_once_that_is_over(cx: &mut TestAppContext) {
        let went = Rc::new(Cell::new(0));
        let hears = went.clone();
        let goes = Goes::new(move |_, _| hears.set(hears.get() + 1));
        cx.update(|cx| {
            let later = goes.later(cx);
            later(Going::OpenComputer(None));
            assert_eq!(went.get(), 0, "never within the change");
        });
        cx.run_until_parked();
        assert_eq!(went.get(), 1);
    }
}
