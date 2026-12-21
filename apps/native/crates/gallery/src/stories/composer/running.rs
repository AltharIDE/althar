//! `composer/Running`: `<Running processes onStop? onDismiss? onOutput? onOpenUrl? defaultOpen? />`.

use althar_kit_composer::running::{Running, RunningProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/composer/Running/Running.tsx", "Running", running);
}

/// `StopOne`'s own state: the processes it has stopped, which its render filters out of the list as `useState` does.
const STOP_ONE: &str = "composer-running--stop-one";

pub fn running(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut de = props.de::<RunningProps>();
    let stopped = (props.story() == STOP_ONE)
        .then(|| window.use_keyed_state((props.id(), "stopped"), cx, |_, _| Vec::<String>::new()));
    if let Some(stopped) = &stopped {
        let gone = stopped.read(cx).clone();
        de.processes
            .retain(|p| !gone.iter().any(|id| id == p.id.as_ref()));
    }
    let mut running = Running::new(props.id(), de);
    if let Some(on) = props.handler("onStop") {
        running = running.on_stop(move |id, _, cx| {
            if let Some(stopped) = &stopped {
                stopped.update(cx, |stopped, _| stopped.push(id.to_string()));
            }
            on.call([id]);
        });
    }
    if let Some(on) = props.handler("onDismiss") {
        running = running.on_dismiss(move |id, _, _| on.call([id]));
    }
    if let Some(on) = props.handler("onOutput") {
        running = running.on_output(move |id, _, _| on.call([id]));
    }
    if let Some(on) = props.handler("onOpenUrl") {
        running = running.on_open_url(move |id, _, _| on.call([id]));
    }
    if let Some(on) = props.handler("onOpenChange") {
        running = running.on_open_change(move |open, _, _| on.call([open]));
    }
    running.into_any_element()
}
