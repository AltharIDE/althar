//! `chrome/RoomSwitch`: the project window's only navigation. Tasks (the conversation and the board, either or both,
//! as its layout says), its artifacts beside it, the two switched between most, then its automations, or the
//! project's settings in their place. A dot says the conversation has news while you are elsewhere; a violet one that
//! something waits on you there; a cobalt one that an artifact is still being drawn. The shortcuts are the consumer's
//! to bind; the switch names them.
//!
//! It is a [`Segmented`] of the views, which [`room_options`] makes, as a project's header makes its faces.

use althar_kit::{
    foundations::{Room, keys::mod_key},
    primitives::{Dot, OptionTip, Segmented, SegmentedOption},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, IntoElement, Refineable, RenderOnce, SharedString, StyleRefinement, Styled,
    Window,
};
use serde::Deserialize;

/// The views it offers: Tasks, with either pane or both, is one; Artifacts beside it, the two switched between most.
const ROOMS: [Room; 4] = [
    Room::Both,
    Room::Artifacts,
    Room::Automations,
    Room::Settings,
];

/// The view a switch shows as on: Tasks, with either pane or both.
pub fn room_face(room: Room) -> Room {
    match room {
        Room::Talk | Room::Board => Room::Both,
        other => other,
    }
}

/// What the project's artifacts hold for you: one new to you, or, with none, one being drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArtifactsNews {
    New,
    Drawing,
}

/// What a story's JSON gives a switch, beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoomOptionsOf {
    /// The conversation has something you haven't seen.
    pub news: bool,
    /// Something in the project's settings waits on you.
    pub needs_you: bool,
    /// One of its automations paused itself, and says why.
    pub automations_need_you: bool,
    pub artifacts: Option<ArtifactsNews>,
    /// The shortcuts, as the tooltip shows them; off where `text.key` gives none.
    #[serde(skip)]
    pub no_shortcuts: bool,
}

fn name_of(room: Room) -> &'static str {
    let said = words().kit.chrome.room_switch.room;
    match room {
        Room::Talk => said.talk,
        Room::Board => said.board,
        Room::Both => said.both,
        Room::Automations => said.automations,
        Room::Artifacts => said.artifacts,
        Room::Settings => said.settings,
    }
}

/// The views as a switch's options, each with its dot: the switch's own, and a project's header's faces.
pub fn room_options(of: &RoomOptionsOf) -> Vec<SegmentedOption> {
    let t = words().kit.chrome.room_switch;
    let yours = |room: Room| {
        (room == Room::Settings && of.needs_you)
            || (room == Room::Automations && of.automations_need_you)
    };
    let dot_of = |room: Room| -> Option<(Dot, &'static str)> {
        if room == Room::Both && of.news {
            Some((Dot::New, t.news))
        } else if room == Room::Artifacts && of.artifacts == Some(ArtifactsNews::New) {
            Some((Dot::Yours, t.ready))
        } else if room == Room::Artifacts && of.artifacts == Some(ArtifactsNews::Drawing) {
            Some((Dot::Live, t.drawing))
        } else if yours(room) {
            Some((Dot::Yours, t.yours))
        } else {
            None
        }
    };
    ROOMS
        .iter()
        .enumerate()
        .map(|(i, &room)| {
            let key = if of.no_shortcuts {
                String::new()
            } else {
                mod_key(&(i + 1).to_string())
            };
            let mut option = SegmentedOption::new(room.as_str(), name_of(room));
            // Its name is on it; a tooltip only says its shortcut, where it has one.
            if !key.is_empty() {
                option.tooltip = Some(OptionTip {
                    label: name_of(room).into(),
                    kbd: Some(key.into()),
                });
            }
            if let Some((dot, label)) = dot_of(room) {
                option.dot = Some(dot);
                option.dot_label = Some(label.into());
            }
            option
        })
        .collect()
}

type OnChange = std::rc::Rc<dyn Fn(Room, &mut Window, &mut App)>;

/// The project window's views: `RoomSwitch::new("rooms", Room::Both).on_change(…)`.
#[derive(IntoElement)]
pub struct RoomSwitch {
    id: ElementId,
    value: Room,
    of: RoomOptionsOf,
    on_change: Option<OnChange>,
    style: StyleRefinement,
}

impl RoomSwitch {
    pub fn new(id: impl Into<ElementId>, value: Room) -> RoomSwitch {
        RoomSwitch {
            id: id.into(),
            value,
            of: RoomOptionsOf::default(),
            on_change: None,
            style: StyleRefinement::default(),
        }
    }

    /// Where it stands, and what its dots say, as a story's JSON gives them.
    pub fn of(mut self, value: Room, of: RoomOptionsOf) -> RoomSwitch {
        self.value = value;
        self.of = of;
        self
    }

    /// The conversation has something you haven't seen.
    pub fn news(mut self, news: bool) -> RoomSwitch {
        self.of.news = news;
        self
    }

    /// Something in the project's settings waits on you.
    pub fn needs_you(mut self, needs_you: bool) -> RoomSwitch {
        self.of.needs_you = needs_you;
        self
    }

    /// One of its automations paused itself.
    pub fn automations_need_you(mut self, on: bool) -> RoomSwitch {
        self.of.automations_need_you = on;
        self
    }

    pub fn artifacts(mut self, artifacts: Option<ArtifactsNews>) -> RoomSwitch {
        self.of.artifacts = artifacts;
        self
    }

    /// Without the shortcuts a tooltip names (`text.key` giving none).
    pub fn no_shortcuts(mut self) -> RoomSwitch {
        self.of.no_shortcuts = true;
        self
    }

    pub fn on_change(mut self, on: impl Fn(Room, &mut Window, &mut App) + 'static) -> RoomSwitch {
        self.on_change = Some(std::rc::Rc::new(on));
        self
    }
}

impl Styled for RoomSwitch {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for RoomSwitch {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let face: SharedString = room_face(self.value).as_str().into();
        let mut switch = Segmented::new(self.id, room_options(&self.of), Some(face))
            .label(words().kit.chrome.room_switch.label);
        if let Some(on) = self.on_change {
            switch = switch.on_change(move |value, window, cx| {
                if let Some(room) = Room::ALL
                    .into_iter()
                    .find(|room| room.as_str() == value.as_ref())
                {
                    on(room, window, cx);
                }
            });
        }
        switch.style().refine(&self.style);
        switch
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement, Role};

    use super::*;
    use crate::offline::harness;

    fn names(of: &RoomOptionsOf) -> Vec<String> {
        room_options(of)
            .iter()
            .map(|o| o.label.to_string())
            .collect()
    }

    /// `InOrder`: its views in order.
    #[test]
    fn offers_its_views_in_order() {
        assert_eq!(
            names(&RoomOptionsOf::default()),
            ["Tasks", "Artifacts", "Automations", "Settings"]
        );
    }

    /// `BoardAloneWithNews`: the board alone is still Tasks.
    #[test]
    fn the_board_alone_is_tasks() {
        assert_eq!(room_face(Room::Board), Room::Both);
        assert_eq!(room_face(Room::Talk), Room::Both);
        assert_eq!(room_face(Room::Settings), Room::Settings);
    }

    /// The dots: each view's, and what it says to a screen reader.
    #[test]
    fn each_dot_says_what_it_means() {
        let dot = |of: RoomOptionsOf, at: usize| {
            let o = room_options(&of).remove(at);
            (o.dot, o.dot_label.map(|l| l.to_string()))
        };
        let of = |f: fn(&mut RoomOptionsOf)| {
            let mut o = RoomOptionsOf::default();
            f(&mut o);
            o
        };
        assert_eq!(
            dot(of(|o| o.news = true), 0),
            (Some(Dot::New), Some("new messages".into()))
        );
        assert_eq!(
            dot(of(|o| o.artifacts = Some(ArtifactsNews::New)), 1),
            (Some(Dot::Yours), Some("new to you".into()))
        );
        assert_eq!(
            dot(of(|o| o.artifacts = Some(ArtifactsNews::Drawing)), 1),
            (Some(Dot::Live), Some("being drawn".into()))
        );
        assert_eq!(
            dot(of(|o| o.automations_need_you = true), 2),
            (Some(Dot::Yours), Some("needs you".into()))
        );
        assert_eq!(
            dot(of(|o| o.needs_you = true), 3),
            (Some(Dot::Yours), Some("needs you".into()))
        );
        assert_eq!(dot(RoomOptionsOf::default(), 3), (None, None));
    }

    /// `NoShortcuts`: a view says nothing it doesn't already show; otherwise it names its shortcut.
    #[test]
    fn a_tooltip_says_only_its_shortcut() {
        let with = room_options(&RoomOptionsOf::default());
        assert_eq!(
            with[1].tooltip.as_ref().unwrap().kbd.as_deref(),
            Some(mod_key("2").as_str())
        );
        let without = room_options(&RoomOptionsOf {
            no_shortcuts: true,
            ..Default::default()
        });
        assert!(without.iter().all(|o| o.tooltip.is_none()));
    }

    /// `Tasks`, `ArtifactNew`, `SettingsNeedYou`: radios named with their dot's words, the face checked.
    #[test]
    fn its_views_are_radios_named_with_their_dots() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            RoomSwitch::new("rooms", Room::Board)
                .news(true)
                .artifacts(Some(ArtifactsNews::New))
                .needs_you(true)
                .into_any_element()
        });
        let tasks = harness::node(cx, Role::RadioButton, "Tasks , new messages");
        assert_eq!(format!("{:?}", tasks.node.toggled()), "Some(True)");
        harness::node(cx, Role::RadioButton, "Artifacts , new to you");
        harness::node(cx, Role::RadioButton, "Automations");
        harness::node(cx, Role::RadioButton, "Settings , needs you");
    }

    /// `Switching`: pressing a view asks for it.
    #[test]
    fn pressing_a_view_asks_for_it() {
        let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut app = harness::app();
        let seen = asked.clone();
        let cx = harness::open(&mut app, move |_, _| {
            let seen = seen.clone();
            RoomSwitch::new("rooms", Room::Both)
                .on_change(move |room, _, _| seen.borrow_mut().push(room))
                .into_any_element()
        });
        let artifacts = harness::node(cx, Role::RadioButton, "Artifacts");
        harness::click(harness::middle(&artifacts), cx);
        assert_eq!(*asked.borrow(), [Room::Artifacts]);
    }
}
