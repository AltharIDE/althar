//! Connecting one service beside what needs it: a task's outputs (the renderer's `ConnectPanel.tsx`). The walk is the same
//! card Settings shows, in a side panel; its way back steps back a step, as Escape does, and Escape at the start closes it.

use std::rc::Rc;

use althar_kit::css::{Module, el};
use althar_kit::primitives::{SidePanel, SidePanelBody, SidePanelTitle};
use althar_kit_setup::ConnectCardAlign;
use gpui_kit::{App, ParentElement as _, Styled as _, Window, px};

use super::card::text;
use super::flow_view::connect_flow;
use super::walk::Connect;
use crate::shared::words::service_name;
use crate::styles;

static STYLES: Module = styles::module("renderer/features/connections/Connections.module.css");

/// The walk in to a service, in a panel; `home` is the computer what connects is kept on.
pub fn connect_panel(
    walk: &Rc<Connect>,
    home: &str,
    on_close: impl Fn(&mut Window, &mut App) + Clone + 'static,
) -> SidePanel {
    let title = text().connect(service_name(walk.service));
    let (escapes, closes) = (walk.clone(), on_close.clone());
    let mut panel = SidePanel::new("connect", title.clone(), on_close)
        .head(SidePanelTitle::new("connect-title", title))
        // Escape steps back a step before it closes the panel.
        .on_key_down(move |event, window, cx| {
            let key = &event.keystroke;
            if key.key == "escape"
                && !key.modifiers.modified()
                && !window.default_prevented()
                && escapes.back()
            {
                window.prevent_default();
                cx.stop_propagation();
            }
        });
    if walk.shown().way.is_some() {
        let steps = walk.clone();
        panel = panel.on_back(move |window, cx| {
            if !steps.back() {
                closes(window, cx);
            }
        });
    }
    let flow = connect_flow("connect-flow", walk, home, true, ConnectCardAlign::Centre);
    panel.child(
        SidePanelBody::new("connect-body")
            // `.sideBody`: closer to the head than a panel's own body.
            .pt(px(18.))
            .child(el(&STYLES, "side").element(flow)),
    )
}
