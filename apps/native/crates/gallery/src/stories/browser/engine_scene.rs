//! The browser engine on its way, in a page's place: native's own, so its stories are too (`own/browser.json`). Each says how
//! far it is (`got` or `done` of `total` bytes, `checking`), or why it isn't there (`away`).

use althar_kit::engine::{Away, Coming, Pace, Stands};
use althar_kit_browser::EngineScene;
use gpui_kit::{AnyElement, App, IntoElement, Window};
use serde::Deserialize;

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("own/browser/EngineScene", "EngineScene", engine_scene);
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Given {
    got: Option<u64>,
    done: Option<u64>,
    total: u64,
    stalled: bool,
    again: bool,
    /// How far it had come before: where the drawing rests, as it never goes back.
    reached: Option<f32>,
    away: Option<String>,
    opening: Option<f32>,
}

fn engine_scene(props: &Props, _: &mut Window, cx: &mut App) -> AnyElement {
    let given = props.de::<Given>();
    let id = props.id();
    let reached = given.reached.unwrap_or_default();
    if let Some(along) = given.opening {
        return EngineScene::opening(id, along).into_any_element();
    }
    if let Some(away) = &given.away {
        let away = match away.as_str() {
            "damaged" => Away::Damaged,
            "disk" => Away::Disk,
            "start" => Away::Start,
            "unsupported" => Away::Unsupported,
            _ => Away::Network,
        };
        return EngineScene::away(id, away)
            .reached(reached)
            .on_again(|_, _| ())
            .on_outside(|_, _| ())
            .into_any_element();
    }
    let total = given.total;
    let coming = match (given.got, given.done) {
        (Some(got), _) => Coming::Getting { got, total },
        (_, Some(done)) => Coming::Unpacking { done, total },
        _ => Coming::Checking,
    };
    let now = cx.background_executor().now();
    let stands = Stands {
        coming,
        pace: Pace::new(given.reached.unwrap_or_else(|| coming.along()), now),
        stalled: given.stalled,
        again: given.again,
    };
    EngineScene::coming(id, stands).into_any_element()
}
