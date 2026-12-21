//! A project's screen, drawn around its work (the renderer's `features/project/ProjectView.tsx`, the screen's own: its
//! header and its panes). The conversation's thread and composer, and the board, are drawn by their own modules and given
//! here as elements; this places them, and says the project in the header: its mark and name as the screen's heading, what
//! runs and what waits on the person, the views, and the home's layout from ⋯.
//!
//! One drawing function, no model: the screen that owns the project calls [`project`] from its `render`, and hears what the
//! person asks of it as a [`ProjectIntent`].

use std::rc::Rc;

use althar_kit::foundations::{ProjectInk, Room as KitRoom};
use althar_kit::primitives::{LinkButton, Problem};
use althar_kit_chrome::pane_layout::{
    Pane as KitPane, PaneLayoutGroup, PaneLayoutProps, Shown as KitShown,
};
use althar_kit_chrome::project_header::{ProjectHeader, ProjectHeaderProps};
use althar_kit_chrome::work_status::WorkNeed as KitNeed;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::rooms::{Pane, Room, Shown};
use crate::features::board::needs::WorkNeed;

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
    /// Which of the conversation and the board show on the home (`shown_of(room)`).
    pub panes: Shown,
    /// The conversation is on the right of the board.
    pub swapped: bool,
    /// A pane shown or hidden by a key: the keys the menu names (`c` for the conversation, `b` for the board).
    pub keys: bool,
    /// What went wrong with the project's own work, over its panes; the person may dismiss it.
    pub error: Option<&'a str>,
    /// Drawn by the screen; this places it.
    pub conversation: AnyElement,
    /// [`board`](crate::features::board::view::board), drawn by the screen; this places it.
    pub board: AnyElement,
}

/// What a press on the project screen asks of its screen.
#[derive(Clone, Debug, PartialEq)]
pub enum ProjectIntent {
    /// A view was chosen, or the project's mark and name pressed (the board) (`onRoom`).
    Room(Room),
    /// A pane checked or unchecked in the layout (`togglePane`).
    TogglePane(Pane),
    /// Which side the conversation is on (`swap`).
    SwapPanes,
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

/// The project's header: the bar a task has, with the project's mark and name for its crumb, as the screen's heading.
fn header(shown: &ProjectShown<'_>, on: &On) -> ProjectHeader {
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
    if let Some(thread_id) = shown.first_need {
        let (tell, thread_id) = (on.clone(), thread_id.to_owned());
        header = header.on_yours(move |window, cx| {
            tell(
                ProjectIntent::OpenNeed {
                    thread_id: thread_id.clone(),
                },
                window,
                cx,
            )
        });
    }
    let tell = on.clone();
    header = header
        .on_room(move |room, window, cx| tell(ProjectIntent::Room(room_from(room)), window, cx));
    // Home's layout, from ⋯: each pane a check, then which side the conversation is on.
    let (toggle, swap) = (on.clone(), on.clone());
    let mut layout = PaneLayoutGroup::new(PaneLayoutProps {
        shown: KitShown {
            talk: shown.panes.talk,
            board: shown.panes.board,
        },
        swapped: shown.swapped,
        keys: althar_kit_chrome::pane_layout::Keys {
            talk: shown.keys.then(|| "c".into()),
            board: shown.keys.then(|| "b".into()),
        },
        // The terminal bar along the window's foot is the screen's own (`features/runs`), not ported.
        foot: None,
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
    .on_swap(move |window, cx| swap(ProjectIntent::SwapPanes, window, cx));
    if !(shown.panes.talk || shown.panes.board) {
        // Away from the home, there is no layout to change.
        layout = layout.on_toggle(|_, _, _| {});
    }
    header.panes(layout)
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

/// One pane of the home: it takes what room it is given, and clips what it draws.
// kit: chrome/Pane once ported
fn pane(key: &str, label: Option<&'static str>, body: AnyElement) -> AnyElement {
    // styles: Project.module.css once compiled (`.talk`, `.board`: a column that grows, the board with 16px on its left).
    let mut pane = div()
        .id(id_of(key))
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.))
        .overflow_hidden();
    // The board names its own region; the conversation's is named here.
    if let Some(label) = label {
        pane = pane.role(Role::Region).aria_label(label);
    }
    if key == "board" {
        pane = pane.pl(px(16.));
    }
    pane.child(body).into_any_element()
}

/// The project's screen: its header, then its panes, the conversation beside the board, each shown or not, the
/// conversation on the board's right where the person swapped them.
///
/// Away from the home (automations, artifacts, settings) no pane shows: those views are drawn by the screen in their
/// place, under the same header.
pub fn project(shown: ProjectShown<'_>, on: On) -> AnyElement {
    let bar = header(&shown, &on);
    let both = shown.panes.talk && shown.panes.board;
    let mut rooms = div().id(id_of("rooms")).flex().flex_1().min_h(px(0.));
    if both && shown.swapped {
        rooms = rooms.flex_row_reverse();
    } else {
        rooms = rooms.flex_row();
    }
    if shown.panes.talk {
        rooms = rooms.child(pane(
            "talk",
            Some(words().app.projects.project_view.conversation),
            shown.conversation,
        ));
    }
    if shown.panes.board {
        rooms = rooms.child(pane("board", None, shown.board));
    }
    // styles: Project.module.css once compiled (`.window`: a column over the whole height).
    div()
        .id(id_of("window"))
        .flex()
        .flex_col()
        .size_full()
        .child(bar)
        .children(shown.error.map(|error| failure(error, &on)))
        .child(rooms)
        .into_any_element()
}
