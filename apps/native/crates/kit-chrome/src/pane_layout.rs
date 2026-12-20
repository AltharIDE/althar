//! `chrome/PaneLayout`: the panes of a project's home, the conversation with its coordinator and the board of its work,
//! either or both, and which side the conversation is on. They are laid out from the Layout group of the header's ⋯
//! menu ([`crate::project_header::ProjectHeader`]), not from controls of their own, so the header holds only where you
//! are and what runs. Each pane is a check; one stays showing, so the only one showing can't be unchecked, and sides
//! change only while both show. The terminal bar along the window's foot is a check too, when the consumer gives it.
//! The keys are the consumer's to bind; the menu names them.

use std::rc::Rc;

use althar_kit::primitives::{ItemProps, MenuCheckboxItem, MenuGroup};
use althar_words::{types::PaneLayoutText, words};
use gpui_kit::{App, IntoElement, ParentElement, RenderOnce, SharedString, Window};
use serde::{Deserialize, Serialize};

/// A pane of the home.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Pane {
    Talk,
    Board,
}

/// The panes in the order the menu lists them.
pub const PANES: [Pane; 2] = [Pane::Talk, Pane::Board];

/// Which panes show now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Shown {
    pub talk: bool,
    pub board: bool,
}

impl Shown {
    pub fn of(&self, pane: Pane) -> bool {
        match pane {
            Pane::Talk => self.talk,
            Pane::Board => self.board,
        }
    }
}

/// Each pane's key, as the menu says it; the consumer binds them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Keys {
    pub talk: Option<SharedString>,
    pub board: Option<SharedString>,
}

impl Keys {
    pub fn of(&self, pane: Pane) -> Option<SharedString> {
        match pane {
            Pane::Talk => self.talk.clone(),
            Pane::Board => self.board.clone(),
        }
    }
}

/// The terminal and runs bar along the window's foot: whether it shows, and its key.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Foot {
    pub shown: bool,
    pub key: Option<SharedString>,
}

/// What a story's JSON gives the Layout group, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PaneLayoutProps {
    pub shown: Shown,
    /// The conversation is on the right of the board.
    pub swapped: bool,
    pub keys: Keys,
    /// Without it, no entry for the terminal bar.
    pub foot: Option<Foot>,
}

type On<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// The Layout group of a menu: each pane as a check, with its key, then which side the conversation is on, then the
/// terminal bar where the consumer gives it. Cloned whole, as a header passes it on to the menu it makes.
#[derive(Clone, IntoElement)]
pub struct PaneLayoutGroup {
    props: PaneLayoutProps,
    on_toggle: Option<On<Pane>>,
    on_swap: Option<Then>,
    on_foot_toggle: Option<Then>,
    text: PaneLayoutText,
}

impl PaneLayoutGroup {
    pub fn new(props: PaneLayoutProps) -> PaneLayoutGroup {
        PaneLayoutGroup {
            props,
            on_toggle: None,
            on_swap: None,
            on_foot_toggle: None,
            text: words().kit.chrome.pane_layout,
        }
    }

    /// A pane checked or unchecked: show it, or hide it.
    pub fn on_toggle(mut self, on: impl Fn(Pane, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(on));
        self
    }

    pub fn on_swap(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_swap = Some(Rc::new(on));
        self
    }

    /// The terminal bar's check pressed.
    pub fn on_foot_toggle(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_foot_toggle = Some(Rc::new(on));
        self
    }

    /// The words, where the consumer's differ.
    pub fn text(mut self, text: PaneLayoutText) -> Self {
        self.text = text;
        self
    }

    /// Whether a pane's check is disabled: the only one showing stays.
    pub fn locked(&self, pane: Pane) -> bool {
        let shown = self.props.shown;
        shown.of(pane) && !(shown.talk && shown.board)
    }
}

impl RenderOnce for PaneLayoutGroup {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = self.text;
        let shown = self.props.shown;
        let both = shown.talk && shown.board;
        let mut group = MenuGroup::new(t.layout);
        for pane in PANES {
            let on = self.on_toggle.clone();
            group = group.child(
                MenuCheckboxItem::new(
                    match pane {
                        Pane::Talk => t.talk,
                        Pane::Board => t.board,
                    },
                    shown.of(pane),
                )
                .props(ItemProps {
                    kbd: self.props.keys.of(pane),
                    // The only pane showing stays.
                    disabled: self.locked(pane),
                    ..ItemProps::default()
                })
                .on_checked_change(move |_, window, cx| {
                    if let Some(on) = &on {
                        on(pane, window, cx);
                    }
                }),
            );
        }
        let on_swap = self.on_swap.clone();
        group = group.child(
            MenuCheckboxItem::new(t.talk_right, self.props.swapped)
                .disabled(!both)
                .on_checked_change(move |_, window, cx| {
                    if let Some(on) = &on_swap {
                        on(window, cx);
                    }
                }),
        );
        if let Some(foot) = self.props.foot {
            let on = self.on_foot_toggle.clone();
            group = group.child(
                MenuCheckboxItem::new(t.foot, foot.shown)
                    .props(ItemProps {
                        kbd: foot.key,
                        ..ItemProps::default()
                    })
                    .on_checked_change(move |_, window, cx| {
                        if let Some(on) = &on {
                            on(window, cx);
                        }
                    }),
            );
        }
        group
    }
}

#[cfg(test)]
mod tests {
    use super::{Foot, Pane, PaneLayoutGroup, PaneLayoutProps, Shown};

    /// The only pane showing can't be hidden; with both showing, either can.
    #[test]
    fn the_only_pane_showing_stays() {
        let alone = PaneLayoutGroup::new(PaneLayoutProps {
            shown: Shown {
                talk: false,
                board: true,
            },
            ..PaneLayoutProps::default()
        });
        assert!(alone.locked(Pane::Board));
        assert!(!alone.locked(Pane::Talk));
        let both = PaneLayoutGroup::new(PaneLayoutProps {
            shown: Shown {
                talk: true,
                board: true,
            },
            ..PaneLayoutProps::default()
        });
        assert!(!both.locked(Pane::Board) && !both.locked(Pane::Talk));
    }

    /// A story's panes read straight from its JSON.
    #[test]
    fn its_props_read_as_the_story_gives_them() {
        let props: PaneLayoutProps = serde_json::from_str(
            r#"{"shown":{"talk":true,"board":true},"swapped":false,"keys":{"talk":"c","board":"b"},"foot":{"shown":true,"key":"t"}}"#,
        )
        .unwrap();
        assert_eq!(props.keys.of(Pane::Talk).as_deref(), Some("c"));
        assert_eq!(
            props.foot,
            Some(Foot {
                shown: true,
                key: Some("t".into())
            })
        );
    }
}
