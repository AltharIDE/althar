//! `chrome/Updates`: `<Updates rows onHide? still? onCheck? checking? open? onOpenChange?>`, and the stories' own
//! `Held`, which puts one aside as the bar does (the row's × is there, its press is a play's).

use althar_kit_chrome::updates::{
    Act, Still, UpdateEnd, UpdateKind, UpdateRow, Updates, UpdatesProps,
};
use gpui_kit::{AnyElement, App, IntoElement, Window, div, px};
use gpui_kit::{ParentElement as _, Styled as _};

use crate::tree::{Handler, Props, Registry};

const STORIES: &str = "src/chrome/Updates/Updates.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component("src/chrome/Updates/Updates.tsx", "Updates", updates);
    registry.inline("src/chrome/Updates/Updates.tsx", "Updates");
    registry.local(STORIES, "Held", held);
}

/// A row's end, read by hand: it holds the story's handlers, which no JSON reads.
fn end_of(end: &Props) -> Option<UpdateEnd> {
    let label = || end.text("label");
    let press = |on: Option<Handler>| {
        move |_: &mut Window, _: &mut App| {
            if let Some(on) = &on {
                on.call(());
            }
        }
    };
    Some(match end.str("kind")? {
        "press" => UpdateEnd::Press {
            label: label(),
            on_press: Act::default(),
        }
        .on_press(press(end.handler("onPress"))),
        "ask" => UpdateEnd::Ask {
            label: label(),
            on_press: Act::default(),
            on_cancel: Act::default(),
        }
        .on_press(press(end.handler("onPress")))
        .on_cancel(press(end.handler("onCancel"))),
        "cancel" => UpdateEnd::Cancel {
            on_press: Act::default(),
        }
        .on_press(press(end.handler("onPress"))),
        "steps" => UpdateEnd::Steps {
            steps: end.get("steps")?,
            at: end.f32("at")? as usize,
        },
        "count" => UpdateEnd::Count {
            done: f64::from(end.f32("done")?),
            of: f64::from(end.f32("of")?),
        },
        "spinner" => UpdateEnd::Spinner,
        "copy" => UpdateEnd::Copy {
            command: end.text("command"),
        },
        _ => return None,
    })
}

/// The rows, as the story gives them.
fn rows(props: &Props) -> Vec<UpdateRow> {
    props
        .list("rows")
        .into_iter()
        .filter_map(|row| {
            Some(UpdateRow {
                kind: row.get("kind")?,
                tone: row.get("tone")?,
                title: row.text("title"),
                line: row.str("line").map(|line| line.to_string().into()),
                end: row.at("end").and_then(|end| end_of(&end)),
                hides: row.bool("hides"),
                who: row.text("who"),
            })
        })
        .collect()
}

fn updates_of(props: &Props, hide: bool, gone: &[UpdateKind]) -> Updates {
    let mut shown = props.de::<UpdatesProps>();
    shown.rows = rows(props)
        .into_iter()
        .filter(|row| !gone.contains(&row.kind))
        .collect();
    // `still={left.length === 0 ? { where: 'Settings › Computers' } : null}`, the stories' own.
    if hide && !gone.is_empty() && shown.rows.is_empty() {
        shown.still = Some(Still {
            place: "Settings › Computers".into(),
        });
    }
    let mut updates = Updates::new(props.id(), shown);
    if hide || props.handler("onHide").is_some() {
        let on = props.handler("onHide");
        updates = updates.on_hide(move |kind, _, _| {
            if let Some(on) = &on {
                on.call([format!("{kind:?}").to_lowercase()]);
            }
        });
    }
    if let Some(on) = props.handler("onCheck") {
        updates = updates.on_check(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onShow") {
        updates = updates.on_show(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpenChange") {
        updates = updates.on_open_change(move |open, _, _| on.call([open]));
    }
    updates
}

fn updates(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    updates_of(props, false, &[]).into_any_element()
}

/// `Held`: a flex box, its end at the right; what's put aside goes, held in its state, and with nothing left it says
/// where they still are.
fn held(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let hidden =
        window.use_keyed_state((props.id(), "hidden"), cx, |_, _| Vec::<UpdateKind>::new());
    let gone = hidden.read(cx).clone();
    let updates = updates_of(props, true, &gone).on_hide(move |kind, window, cx| {
        hidden.update(cx, |hidden, _| hidden.push(kind));
        window.refresh();
    });
    div()
        .flex()
        .items_start()
        .justify_end()
        .min_h(px(420.))
        .p(px(8.))
        .child(updates)
        .into_any_element()
}
