//! A project's screen, drawn around its work (the renderer's `features/project/ProjectView.tsx`, the screen's own: its
//! header and its panes). The conversation's thread and composer, and the board, are drawn by their own modules and given
//! here as elements; this places them, and says the project in the header: its mark and name as the screen's heading, what
//! runs and what waits on the person, the views, and the home's layout from ⋯.
//!
//! One drawing function, no model: the screen that owns the project calls [`project`] from its `render`, and hears what the
//! person asks of it as a [`ProjectIntent`].

use std::rc::Rc;

use althar_kit::css::{Module, el};
use althar_kit::foundations::{ProjectInk, Room as KitRoom};
use althar_kit::primitives::{LinkButton, Problem};
use althar_kit_chrome::pane_layout::{
    Foot, Pane as KitPane, PaneLayoutGroup, PaneLayoutProps, Shown as KitShown,
};
use althar_kit_chrome::project_header::{
    ProjectHeader, ProjectHeaderProps, ProjectPart as KitPart,
};
use althar_kit_chrome::room_switch::ArtifactsNews;
use althar_kit_chrome::work_status::WorkNeed as KitNeed;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, Styled as _, Window, div, px,
};

use super::front::ProjectPart;
use super::rooms::{Pane, Room, Shown};
use crate::features::board::needs::WorkNeed;
use crate::styles;
use crate::views::brands::service_mark;

static STYLES: Module = styles::module("renderer/features/project/Project.module.css");

/// What the project screen draws.
pub struct ProjectShown<'a> {
    pub name: &'a str,
    /// The project's id: its mark is made of it.
    pub seed: &'a str,
    /// Its ink, as data names it ("teal").
    pub ink: &'a str,
    /// How many tasks an agent is on (`lanes.at_work`); none until the board is read.
    pub running: Option<usize>,
    /// How many wait on the person (`yours_of(lanes)`); none until the board is read.
    pub yours: Option<usize>,
    /// The thread the count opens (`first_need_of`).
    pub first_need: Option<&'a str>,
    /// What waits on the person, for the count's preview.
    pub needs: &'a [WorkNeed],
    pub room: Room,
    /// What it is made of, in its ⋯: its repositories and its trackers.
    pub parts: Vec<ProjectPart>,
    /// Something its work goes to waits on the person: a dot on its settings.
    pub settings_need_you: bool,
    /// What its artifacts have to say, by their room: one finished that you haven't opened, or one being drawn.
    pub artifacts: Option<ArtifactsNews>,
    /// An artifact is open in their room: its own row stands in place of the header.
    pub bare: bool,
    /// One of its automations paused itself: a violet dot by their room.
    pub automations_need_you: bool,
    /// Which of the conversation and the board show on the home (`shown_of(room)`).
    pub panes: Shown,
    /// The conversation is on the right of the board.
    pub swapped: bool,
    /// A pane shown or hidden by a key: the keys the menu names (`c` for the conversation, `b` for the board).
    pub keys: bool,
    /// What went wrong with the project's own work, over its panes; the person may dismiss it.
    pub error: Option<&'a str>,
    /// The conversation and the board, as [`rooms`] has them.
    pub rooms: AnyElement,
    /// Where Run runs and the Run button, in the header; none until what it runs is read.
    pub runs: Vec<AnyElement>,
    /// The dialog open over the screen, from Run's list.
    pub over: Option<AnyElement>,
    /// An aside on its way to the board, over both.
    pub flying: Option<AnyElement>,
    /// A view that stands in place of the panes (settings), drawn by the screen; this places it.
    pub instead: Option<AnyElement>,
    /// The terminal bar along the foot, and whether it shows.
    pub foot_shown: bool,
    pub foot: AnyElement,
}

/// What the conversation and the board beside each other are drawn from ([`rooms`]).
pub struct RoomsShown {
    /// Which of them show (`shown_of(room)`).
    pub panes: Shown,
    /// The conversation is on the right of the board.
    pub swapped: bool,
    /// How wide the conversation is beside the board, in px, and the divider that says so.
    pub talk_width: f32,
    pub divider: AnyElement,
    /// Drawn by the screen; this places it.
    pub conversation: AnyElement,
    /// What the conversation has open over the board, over it, and in the tree right after the conversation.
    pub laid: Option<AnyElement>,
    /// [`board`](crate::features::board::view::board), drawn by the screen; this places it.
    pub board: AnyElement,
    /// The conversation's composer, under the board while the conversation is hidden.
    pub docked: Option<AnyElement>,
}

/// What a press on the project screen asks of its screen.
#[derive(Clone, Debug, PartialEq)]
pub enum ProjectIntent {
    /// A view was chosen, or the project's mark and name pressed (the board) (`onRoom`).
    Room(Room),
    /// Tasks was chosen, or the project's mark: its home, laid out as it last was.
    Home,
    /// A pane checked or unchecked in the layout (`togglePane`).
    TogglePane(Pane),
    /// Which side the conversation is on (`swap`).
    SwapPanes,
    /// Shows the terminal bar along the foot, or hides it (`setFootShown`).
    ToggleFoot,
    /// Opens a task, from the count's preview, or the first of them (`openYours`, a need's `onOpen`).
    OpenNeed { thread_id: String },
    /// Puts the person in the coordinator's composer; the frame itself doesn't ask it, the board's empty Up next does.
    Talk,
    /// Lets go of the error over the panes (`model.dismissError`).
    DismissError,
}

pub type On = Rc<dyn Fn(ProjectIntent, &mut Window, &mut App)>;

fn room_of(room: Room) -> KitRoom {
    match room {
        Room::Talk => KitRoom::Talk,
        Room::Board => KitRoom::Board,
        Room::Both => KitRoom::Both,
        Room::Automations => KitRoom::Automations,
        Room::Artifacts => KitRoom::Artifacts,
        Room::Settings => KitRoom::Settings,
    }
}

fn room_from(room: KitRoom) -> Room {
    match room {
        KitRoom::Talk => Room::Talk,
        KitRoom::Board => Room::Board,
        KitRoom::Both => Room::Both,
        KitRoom::Automations => Room::Automations,
        KitRoom::Artifacts => Room::Artifacts,
        KitRoom::Settings => Room::Settings,
    }
}

/// A project's ink by the name data gives it; the first of them, clay, where it names none.
fn ink_of(name: &str) -> ProjectInk {
    ProjectInk::ALL
        .into_iter()
        .find(|ink| ink.as_str() == name)
        .unwrap_or(ProjectInk::Clay)
}

fn id_of(key: &str) -> ElementId {
    ElementId::from(SharedString::from(format!("project-{key}")))
}

/// A part of the project, as the kit's menu lists it.
fn part(part: ProjectPart) -> KitPart {
    KitPart {
        id: part.id.into(),
        name: part.name.into(),
        brand: part.brand.map(service_mark),
        open_label: part.open_label.map(SharedString::from),
        on_open: part
            .on_open
            .map(|open| Rc::new(move |_: &mut Window, _: &mut App| open()) as _),
    }
}

/// The project's header: the bar a task has, with the project's mark and name for its crumb, as the screen's heading.
fn header(shown: &mut ProjectShown<'_>, on: &On) -> ProjectHeader {
    let count = |count: Option<usize>| count.map(|count| count as u32);
    let mut header = ProjectHeader::new(
        id_of("header"),
        ProjectHeaderProps {
            name: shown.name.to_owned().into(),
            seed: shown.seed.to_owned().into(),
            ink: ink_of(shown.ink),
            // Until the board is read, where it stands isn't said, rather than said wrong.
            yours: count(shown.yours),
            in_progress: count(shown.running),
            room: room_of(shown.room),
            settings_need_you: Some(shown.settings_need_you),
            automations_need_you: Some(shown.automations_need_you),
            artifacts: shown.artifacts,
            ..ProjectHeaderProps::default()
        },
    )
    .needs(
        shown
            .needs
            .iter()
            .map(|need| {
                let (tell, thread_id) = (on.clone(), need.thread_id.clone());
                KitNeed {
                    id: need.id.clone().into(),
                    kind: need.kind.clone().into(),
                    title: need.title.clone().into(),
                    meta: need.meta.clone().map(SharedString::from),
                    at: need.at.clone().map(SharedString::from),
                    here: need.here,
                    on_open: Some(Rc::new(move |window, cx| {
                        tell(
                            ProjectIntent::OpenNeed {
                                thread_id: thread_id.clone(),
                            },
                            window,
                            cx,
                        )
                    })),
                }
            })
            .collect(),
    );
    // A button whatever waits, which lists it: only a press on it goes to the first, where that has a thread.
    let (tell_need, first) = (on.clone(), shown.first_need.map(str::to_owned));
    header = header.on_yours(move |window, cx| {
        if let Some(thread_id) = first.clone() {
            tell_need(ProjectIntent::OpenNeed { thread_id }, window, cx);
        }
    });
    let tell = on.clone();
    header = header.on_room(move |room, window, cx| {
        let asks = match room_from(room) {
            Room::Both => ProjectIntent::Home,
            room => ProjectIntent::Room(room),
        };
        tell(asks, window, cx)
    });
    // Home's layout, from ⋯: each pane a check, then which side the conversation is on.
    let (toggle, swap, foot) = (on.clone(), on.clone(), on.clone());
    // Away from the home neither pane is checked, and checking one goes back home with it.
    let layout = PaneLayoutGroup::new(PaneLayoutProps {
        shown: KitShown {
            talk: shown.panes.talk,
            board: shown.panes.board,
        },
        swapped: shown.swapped,
        keys: althar_kit_chrome::pane_layout::Keys {
            talk: shown.keys.then(|| "c".into()),
            board: shown.keys.then(|| "b".into()),
        },
        foot: Some(Foot {
            shown: shown.foot_shown,
            key: shown.keys.then(|| "t".into()),
        }),
    })
    .on_toggle(move |pane, window, cx| {
        toggle(
            ProjectIntent::TogglePane(match pane {
                KitPane::Talk => Pane::Talk,
                KitPane::Board => Pane::Board,
            }),
            window,
            cx,
        )
    })
    .on_swap(move |window, cx| swap(ProjectIntent::SwapPanes, window, cx))
    .on_foot_toggle(move |window, cx| foot(ProjectIntent::ToggleFoot, window, cx));
    let mut header = header.panes(layout).parts(
        std::mem::take(&mut shown.parts)
            .into_iter()
            .map(part)
            .collect(),
    );
    for run in std::mem::take(&mut shown.runs) {
        header = header.run(run);
    }
    header
}

/// What went wrong, over the panes, with a way to let go of it.
fn failure(error: &str, on: &On) -> AnyElement {
    let tell = on.clone();
    // styles: Project.module.css once compiled (`.failure`: 16px of room around it).
    div()
        .px(px(16.))
        .pt(px(16.))
        .child(
            Problem::new(id_of("error"), error.to_owned()).action(
                LinkButton::new(
                    id_of("error-dismiss"),
                    words().app.projects.project_view.dismiss,
                )
                .on_click(move |_, window, cx| tell(ProjectIntent::DismissError, window, cx)),
            ),
        )
        .into_any_element()
}

/// The project's panes: the conversation beside the board, each shown or not, the conversation on the board's right where the
/// person swapped them.
pub fn rooms(shown: RoomsShown) -> AnyElement {
    let both = shown.panes.talk && shown.panes.board;
    let classes = match (both, shown.swapped) {
        (true, true) => "rooms both swapped",
        (true, false) => "rooms both",
        _ => "rooms",
    };
    let mut rooms = el(&STYLES, classes).on(div().id(id_of("rooms")));
    if shown.panes.talk {
        let mut talk = el(&STYLES, "talk");
        if both {
            talk = talk.style("width", format!("{}px", shown.talk_width));
        }
        talk = talk.element(shown.conversation);
        if both {
            talk = talk.element(shown.divider);
        }
        rooms = rooms.child(talk);
    }
    // Over the board (`.over`'s level), and after the conversation it is opened from: read there, and tabbed to.
    if let Some(laid) = shown.laid {
        rooms = rooms.element(laid);
    }
    // The board names its own region.
    if shown.panes.board {
        let mut board = el(&STYLES, "board").element(shown.board);
        // The conversation hidden, its composer stays under the board.
        if let Some(composer) = shown.docked {
            board = board.child(el(&STYLES, "dock").element(composer));
        }
        rooms = rooms.child(board);
    }
    rooms.into_any_element()
}

/// The project's screen: its header, then its panes, the conversation beside the board, each shown or not, the
/// conversation on the board's right where the person swapped them.
///
/// Away from the home (automations, artifacts, settings) no pane shows: those views are drawn by the screen in their
/// place, under the same header.
pub fn project(mut shown: ProjectShown<'_>, on: On) -> AnyElement {
    let bar = header(&mut shown, &on);
    let mut window = el(&STYLES, "window").on(div().id(id_of("window")).size_full());
    if !shown.bare {
        window = window.element(bar);
    }
    if let Some(error) = shown.error {
        window = window.element(failure(error, &on));
    }
    window = match shown.instead {
        // No taller than its room, which it fills as it would the window's column on the web: a long page scrolls in
        // it, and the foot stays under it.
        Some(instead) => window.element(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(instead),
        ),
        None => window.element(shown.rooms),
    };
    window = window.element(shown.foot);
    if let Some(flying) = shown.flying {
        window = window.element(flying);
    }
    if let Some(over) = shown.over {
        window = window.element(over);
    }
    window.into_any_element()
}
