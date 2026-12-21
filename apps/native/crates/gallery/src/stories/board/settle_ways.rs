//! `board/SettleWays`: `<SettleWays onDone? doneHint? onKeep? keepHint? onShip? shipHint? onFix? fixHint? onLeave?
//! leaveHint? busy? place? />`.

use althar_kit_board::{SettleWays, SettleWaysProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/board/SettleWays/SettleWays.tsx",
        "SettleWays",
        settle_ways,
    );
}

fn settle_ways(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut ways = props.placed(SettleWays::new(props.id(), props.de::<SettleWaysProps>()));
    if let Some(on) = props.handler("onDone") {
        ways = ways.on_done(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onKeep") {
        ways = ways.on_keep(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onShip") {
        ways = ways.on_ship(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onFix") {
        ways = ways.on_fix(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onLeave") {
        ways = ways.on_leave(move |_, _| on.call(()));
    }
    ways.into_any_element()
}
