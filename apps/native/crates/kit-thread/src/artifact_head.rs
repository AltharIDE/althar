//! `thread/Canvas/ArtifactHead`: an artifact's top row (ADR-104, "Talking to an artifact"): opened from the project's
//! Artifacts, the artifact takes the window as a task does, and this is its one row, in place of the project's. The
//! chat beside it is the artifact's, so the row is the artifact's, never a task's: no step, no state, nothing that
//! waits on the person. The way back to every artifact, then the artifact by its name, which opens the project's
//! artifacts to go to another, and who made it, quietly; at its end what is for the whole artifact (its versions,
//! comments, saving and downloading), which its canvas puts there.
//!
//! Drawn from `ArtifactHead.module.css`.
//!
//! Not as the web's: the web's head renders the window's title bar and its way back itself (`chrome/TitleBar`,
//! `chrome/BackCrumb`), which an area may not import (`packages/ui/layers.js`: "the head belongs in chrome, or takes
//! them as slots"). Here it takes them as slots: the way back is the host's element ([`ArtifactHead::new`]'s `back`,
//! a `BackCrumb` to [`ArtifactHeadText::back`] with the host's `onBack` and `kbd`), and the bar is what the host
//! makes of the row's parts ([`ArtifactHead::bar`], a `TitleBar` with no lights, the host's `end` and `className` on
//! it). Without a bar its parts stand in a row of their own.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, HasPopup},
    css::{El, Module, el},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{Menu, MenuRadioGroup, MenuRadioItem, OpenWith, Pressable},
};
use althar_words::{types::ArtifactHeadText, words};
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled as _, Window, div,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/Canvas/ArtifactHead.module.css");

/// One of the project's artifacts, as the menu its name opens lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArtifactHeadArtifact {
    pub id: SharedString,
    pub title: SharedString,
    pub drawing: bool,
    /// With drawing: its chat isn't at it.
    pub stalled: bool,
}

/// What a story's JSON gives a head, beside its handler and its slots.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArtifactHeadProps {
    /// The artifact the chat is about: its id among `artifacts`, and its title.
    pub current: SharedString,
    pub title: SharedString,
    /// Who made it, in a few words: “Lead of Gift a class”, “Coordinator”.
    pub by: Option<SharedString>,
    /// The project's artifacts, to go to another: newest first.
    pub artifacts: Vec<ArtifactHeadArtifact>,
}

/// The head's words (the web's `artifactHeadText`): its host reads the way back's from them.
pub fn artifact_head_text() -> ArtifactHeadText {
    words().kit.thread.artifact_head
}

type OnPick = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
type Bar = Box<dyn FnOnce(Vec<AnyElement>) -> AnyElement>;

/// An artifact's top row, in place of the project's: the way back, a slash, its name as a menu, who made it.
#[derive(IntoElement)]
pub struct ArtifactHead {
    id: ElementId,
    props: ArtifactHeadProps,
    back: AnyElement,
    bar: Option<Bar>,
    on_pick: Option<OnPick>,
    forced: Forced,
    text: ArtifactHeadText,
}

impl ArtifactHead {
    /// `back` is the way back to every artifact, the window's own: its crumb to [`ArtifactHeadText::back`].
    pub fn new(
        id: impl Into<ElementId>,
        props: ArtifactHeadProps,
        back: impl IntoElement,
    ) -> ArtifactHead {
        ArtifactHead {
            id: id.into(),
            props,
            back: back.into_any_element(),
            bar: None,
            on_pick: None,
            forced: forced::take(Kind::new("button")),
            text: words().kit.thread.artifact_head,
        }
    }

    /// The window's title bar, made of what the row holds from its start: the host's bar with no lights, and at its
    /// end what is for the whole artifact.
    pub fn bar(
        mut self,
        bar: impl FnOnce(Vec<AnyElement>) -> AnyElement + 'static,
    ) -> ArtifactHead {
        self.bar = Some(Box::new(bar));
        self
    }

    /// Another artifact picked from the menu, by its id.
    pub fn on_pick(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> ArtifactHead {
        self.on_pick = Some(Rc::new(on));
        self
    }

    /// The head's own words, where the window says them differently.
    pub fn text(mut self, text: ArtifactHeadText) -> ArtifactHead {
        self.text = text;
        self
    }
}

/// What the menu says under an artifact still being drawn: that its chat is at it, or that it stopped.
fn note(one: &ArtifactHeadArtifact, t: &ArtifactHeadText) -> Option<&'static str> {
    one.drawing.then_some(match one.stalled {
        true => t.undrawn,
        false => t.drawing,
    })
}

impl RenderOnce for ArtifactHead {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let ArtifactHead {
            id,
            props,
            back,
            bar,
            on_pick,
            forced,
            text: t,
        } = self;
        let child = |what: &'static str| {
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.into())
        };

        let trigger = OpenWith(Box::new({
            let (id, title) = (child("name"), props.title.clone());
            move |opening| {
                (
                    Name {
                        id,
                        title,
                        expanded: opening.expanded.unwrap_or(false),
                        focus: opening.focus,
                        popup: opening.popup,
                        forced,
                    }
                    .into_any_element(),
                    true,
                )
            }
        }));
        let mut group = MenuRadioGroup::new(t.others, props.current.clone());
        if let Some(on) = on_pick {
            group = group.on_change(move |picked, window, cx| on(picked, window, cx));
        }
        for one in &props.artifacts {
            let mut item = MenuRadioItem::new(one.id.clone(), one.title.clone());
            if let Some(note) = note(one, &t) {
                item = item.description(note);
            }
            group = group.child(item);
        }

        let mut parts = vec![
            back,
            el(&STYLES, "sep")
                .tag("span")
                .attr("aria-hidden", "true")
                .text("/")
                .into_any_element(),
            Menu::new(child("others"), trigger, t.others)
                .width(300.)
                .child(group)
                .into_any_element(),
        ];
        if let Some(by) = props.by.filter(|by| !by.is_empty()) {
            parts.push(el(&STYLES, "by").tag("span").text(by).into_any_element());
        }
        match bar {
            Some(bar) => bar(parts),
            None => div()
                .flex()
                .items_center()
                .children(parts)
                .into_any_element(),
        }
    }
}

/// The artifact by its name: a button that opens the project's artifacts.
#[derive(IntoElement)]
struct Name {
    id: ElementId,
    title: SharedString,
    expanded: bool,
    focus: FocusHandle,
    popup: Option<HasPopup>,
    forced: Forced,
}

impl RenderOnce for Name {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            focus: Some(self.focus),
            expanded: Some(self.expanded),
            ..Pressable::new(self.id.clone(), self.title.clone(), self.forced)
        }
        .build(window, cx);
        let popup = self.popup;
        el(&STYLES, "name")
            .tag("button")
            .attr("type", "button")
            .attr(
                "aria-expanded",
                if self.expanded { "true" } else { "false" },
            )
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .finish(move |button| {
                button
                    .aria(Aria {
                        has_popup: popup,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .child(el(&STYLES, "title").tag("span").text(self.title))
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::ChevronD).size(14.)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artifact(json: &str) -> ArtifactHeadArtifact {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn its_props_read_from_a_storys_json() {
        let props: ArtifactHeadProps = serde_json::from_str(
            r#"{
                "current": "cnv_g",
                "title": "Gift a class",
                "by": "Lead of Gift a class",
                "artifacts": [
                    { "id": "task_mood", "title": "Mood board for the spring classes", "drawing": true },
                    { "id": "cnv_g", "title": "Gift a class" }
                ],
                "kbd": "esc"
            }"#,
        )
        .unwrap();
        assert_eq!(props.current, "cnv_g");
        assert_eq!(props.by.as_deref(), Some("Lead of Gift a class"));
        assert!(props.artifacts[0].drawing && !props.artifacts[1].drawing);
    }

    #[test]
    fn an_artifact_still_being_drawn_says_so_in_the_menu_and_one_that_stopped_says_that() {
        let t = words().kit.thread.artifact_head;
        assert_eq!(note(&artifact(r#"{ "id": "a", "title": "A" }"#), &t), None);
        assert_eq!(
            note(
                &artifact(r#"{ "id": "a", "title": "A", "drawing": true }"#),
                &t
            ),
            Some(t.drawing)
        );
        assert_eq!(
            note(
                &artifact(r#"{ "id": "a", "title": "A", "drawing": true, "stalled": true }"#),
                &t
            ),
            Some(t.undrawn)
        );
        // stalled alone says nothing: it is only read with drawing
        assert_eq!(
            note(
                &artifact(r#"{ "id": "a", "title": "A", "stalled": true }"#),
                &t
            ),
            None
        );
    }
}
