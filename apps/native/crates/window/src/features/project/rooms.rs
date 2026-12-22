//! A project's home: the conversation with its coordinator, the board of its work, or both side by side, as the Layout
//! group of its header's ⋯ menu says (the kit's PaneLayout); c and b toggle them. One always shows: the only pane showing
//! can't be hidden. Both always fit: the window is never narrower than the narrowest conversation beside the least of the
//! board. From its automations, artifacts or settings, showing a pane goes back home with it. The home's layout is a view
//! (`Room::Both`, `Talk` or `Board`), kept per project as the view it was last on; the views have no shortcut of their own:
//! ⌘ and a number belongs to the window's tabs.

/// The project window's views of its work.
// kit: foundations/Room once ported
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Room {
    /// The conversation with the coordinator.
    Talk,
    Board,
    /// The conversation and the board side by side.
    Both,
    /// The work that starts by itself, on a schedule: the project's automations, each opening as its own page.
    Automations,
    /// What the project's agents made to keep (ADR-104), every lead's and the coordinator's: its canvases today, more
    /// kinds later.
    Artifacts,
    /// The project's settings, in place of its work.
    Settings,
}

impl Room {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [Room; 6] = [
        Room::Talk,
        Room::Board,
        Room::Both,
        Room::Automations,
        Room::Artifacts,
        Room::Settings,
    ];

    /// The room an address names.
    pub fn named(name: &str) -> Option<Room> {
        Room::ALL.into_iter().find(|room| room.as_str() == name)
    }

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Room::Talk => "talk",
            Room::Board => "board",
            Room::Both => "both",
            Room::Automations => "automations",
            Room::Artifacts => "artifacts",
            Room::Settings => "settings",
        }
    }
}

/// A pane of the project's home.
// kit: chrome/Pane once ported
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    Talk,
    Board,
}

/// The home, as it is laid out: both panes, or one alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HomeRoom {
    Both,
    Talk,
    Board,
}

impl From<HomeRoom> for Room {
    fn from(room: HomeRoom) -> Room {
        match room {
            HomeRoom::Both => Room::Both,
            HomeRoom::Talk => Room::Talk,
            HomeRoom::Board => Room::Board,
        }
    }
}

/// The home's layout a view is, none for any other view.
pub fn home_of(room: Room) -> Option<HomeRoom> {
    match room {
        Room::Both => Some(HomeRoom::Both),
        Room::Talk => Some(HomeRoom::Talk),
        Room::Board => Some(HomeRoom::Board),
        Room::Automations | Room::Artifacts | Room::Settings => None,
    }
}

pub fn is_home(room: Room) -> bool {
    home_of(room).is_some()
}

fn alone(pane: Pane) -> HomeRoom {
    match pane {
        Pane::Talk => HomeRoom::Talk,
        Pane::Board => HomeRoom::Board,
    }
}

fn other_of(pane: Pane) -> Pane {
    match pane {
        Pane::Talk => Pane::Board,
        Pane::Board => Pane::Talk,
    }
}

/// Whether each pane shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub talk: bool,
    pub board: bool,
}

impl Shown {
    pub fn of(self, pane: Pane) -> bool {
        match pane {
            Pane::Talk => self.talk,
            Pane::Board => self.board,
        }
    }
}

/// Which panes show on a view: none away from the home.
pub fn shown_of(room: Room) -> Shown {
    Shown {
        talk: room == Room::Both || room == Room::Talk,
        board: room == Room::Both || room == Room::Board,
    }
}

/// The view after a pane is shown or hidden: hidden where the other shows, shown beside it where it doesn't; the only pane
/// showing stays. Away from the home, back to its layout (`home`), the pane showing.
pub fn toggled(room: Room, home: HomeRoom, pane: Pane) -> HomeRoom {
    let Some(room) = home_of(room) else {
        return if shown_of(home.into()).of(pane) {
            home
        } else {
            HomeRoom::Both
        };
    };
    let shown = shown_of(room.into());
    if !shown.of(pane) {
        return HomeRoom::Both;
    }
    if shown.of(other_of(pane)) {
        alone(other_of(pane))
    } else {
        room
    }
}
