//! `thread/Canvas/ArtifactHead`: `<ArtifactHead current title by? artifacts onPick onBack kbd? end? />`.
//!
//! The web's head renders the window's title bar and its way back itself; the native one takes them as slots
//! (`althar_kit_thread::artifact_head`), so its stories are drawn where the chrome area is built too: the story's
//! `onBack` and `kbd` make the crumb, and its `end` goes on the bar.

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    #[cfg(feature = "chrome")]
    registry.component(
        "src/thread/Canvas/ArtifactHead.tsx",
        "ArtifactHead",
        with_chrome::artifact_head,
    );
    #[cfg(not(feature = "chrome"))]
    let _ = registry;
}

#[cfg(feature = "chrome")]
pub use with_chrome::head_of;

#[cfg(feature = "chrome")]
mod with_chrome {
    use althar_kit_chrome::{
        back_crumb::BackCrumb,
        title_bar::{Lights, TitleBar, TitleBarProps},
    };
    use althar_kit_thread::artifact_head::{ArtifactHead, ArtifactHeadProps, artifact_head_text};
    use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

    use crate::tree::Props;

    pub fn artifact_head(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
        head_of(props, props.node("end"))
    }

    /// The head as a story's props make it, with `end` at the end of its row: the story's own, or what a room
    /// puts there (its canvas's versions and actions).
    pub fn head_of(props: &Props, end: Option<AnyElement>) -> AnyElement {
        let id = props.id();
        let back = props.handler("onBack");
        let mut crumb = BackCrumb::new(
            (id.clone(), "back"),
            artifact_head_text().back,
            move |_, _| {
                if let Some(back) = &back {
                    back.call(());
                }
            },
        );
        if let Some(kbd) = props.get::<SharedString>("kbd") {
            crumb = crumb.kbd(kbd);
        }
        let bar_id = (id.clone(), "bar");
        let bar = move |parts: Vec<AnyElement>| {
            let bar = TitleBar::new(
                bar_id,
                TitleBarProps {
                    lights: Lights::None,
                    controls: None,
                },
            );
            let bar = parts.into_iter().fold(bar, TitleBar::child);
            match end {
                Some(end) => bar.end(end),
                None => bar,
            }
            .into_any_element()
        };
        let mut head = ArtifactHead::new(id, props.de::<ArtifactHeadProps>(), crumb, bar);
        if let Some(pick) = props.handler("onPick") {
            head = head.on_pick(move |id, _, _| pick.call(id.to_string()));
        }
        head.into_any_element()
    }
}
