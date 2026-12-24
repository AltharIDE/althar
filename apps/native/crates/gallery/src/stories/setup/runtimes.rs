//! `setup/Runtimes`: `<Runtimes label runtimes onSignIn? onCancel? onCheck? onHelp? onInstall? onAdd? />`, and its
//! stories' `Signing`, which moves a row between signed out and signing in.

use althar_kit_setup::{RuntimeEntry, Runtimes};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};
use serde_json::{Value, json};

use super::said;
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/setup/Runtimes/Runtimes.tsx", "Runtimes", runtimes);
    registry.local(
        "src/setup/Runtimes/Runtimes.stories.tsx",
        "Signing",
        signing,
    );
}

/// The rows of `runtimes`, each with its `detail` drawn.
pub(crate) fn entries(props: &Props) -> Vec<RuntimeEntry> {
    props
        .list("runtimes")
        .into_iter()
        .map(|row| {
            let mut entry: RuntimeEntry = row.de();
            entry.detail = said(&row, "detail");
            entry
        })
        .collect()
}

/// A `Runtimes` over `entries`, hearing the handlers the props give.
fn made(props: &Props, entries: Vec<RuntimeEntry>) -> Runtimes {
    let mut runtimes = Runtimes::new(props.id(), props.text("label"), entries);
    if let Some(on) = props.handler("onSignIn") {
        runtimes = runtimes.on_sign_in(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onCancel") {
        runtimes = runtimes.on_cancel(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onCheck") {
        runtimes = runtimes.on_check(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onHelp") {
        runtimes = runtimes.on_help(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onInstall") {
        runtimes = runtimes.on_install(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onAdd") {
        runtimes = runtimes.on_add(move |_, _| on.call(()));
    }
    runtimes
}

fn runtimes(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    made(props, entries(props)).into_any_element()
}

/// `Signing`: the rows kept in state; a row sent to sign in becomes "signing in" and one cancelled "signed out",
/// each with only its id, name and mark, as the story's `set` makes it.
fn signing(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let start: Vec<Value> = props.get("runtimes").unwrap_or_default();
    let rows = window.use_keyed_state((props.id(), "rows"), cx, |_, _| start);
    let now: Vec<RuntimeEntry> = rows
        .read(cx)
        .iter()
        .map(|row| serde_json::from_value(row.clone()).expect("a row reads as a RuntimeEntry"))
        .collect();
    let mut runtimes = made(props, now);
    for (key, state) in [("onSignIn", "signing-in"), ("onCancel", "signed-out")] {
        let on = props.handler(key);
        let rows = rows.clone();
        let hear = move |id: &SharedString, _: &mut Window, cx: &mut App| {
            if let Some(on) = &on {
                on.call(id.to_string());
            }
            rows.update(cx, |rows, cx| {
                for row in rows.iter_mut().filter(|row| row["id"] == id.as_ref()) {
                    *row = json!({
                        "id": row["id"], "name": row["name"], "brand": row["brand"], "state": state,
                    });
                }
                cx.notify();
            });
        };
        runtimes = if key == "onSignIn" {
            runtimes.on_sign_in(hear)
        } else {
            runtimes.on_cancel(hear)
        };
    }
    runtimes.into_any_element()
}
