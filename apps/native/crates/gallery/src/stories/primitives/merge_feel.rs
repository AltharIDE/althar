//! `MergeFeel.stories.tsx`' own `Places`: the thread's small change, a change on Outputs and a board, on a host that
//! takes each merge into its queue half a second after the press and lands it a few seconds later, or at Land now.
//! Drawn as the export has it, with what its state says put into it.

use std::{rc::Rc, time::Duration};

use gpui_kit::{AnyElement, App, Entity, IntoElement as _, ParentElement as _, Window, div};

use crate::{
    data::{Element, ElementKind, FnRef, Value},
    tree::{Node, Props, Registry},
};

/// From the press to its host saying it's in its queue, and from there to landing.
const TAKEN: Duration = Duration::from_millis(520);
const LANDS: Duration = Duration::from_millis(2600);

pub fn register(registry: &mut Registry) {
    registry.local(
        "src/primitives/MergeFeel/MergeFeel.stories.tsx",
        "Places",
        places,
    );
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Ready,
    Merging,
    Queued,
    Merged,
}

impl Stage {
    fn as_str(self) -> &'static str {
        match self {
            Stage::Ready => "ready",
            Stage::Merging => "merging",
            Stage::Queued => "queued",
            Stage::Merged => "merged",
        }
    }

    /// A board card's lane.
    fn lane(self) -> &'static str {
        match self {
            Stage::Ready => "you",
            Stage::Merging | Stage::Queued => "running",
            Stage::Merged => "settled",
        }
    }
}

/// The host's merge queue: where each merge stands, and the presses taken so far.
#[derive(Default)]
struct Host {
    stages: Vec<(Rc<str>, Stage)>,
    pressed: Vec<(Rc<str>, usize)>,
    /// Told apart by it, so a timer set before Start over does nothing after.
    round: usize,
}

impl Host {
    fn of(&self, id: &str) -> Stage {
        (self.stages.iter())
            .find(|(own, _)| &**own == id)
            .map(|(_, stage)| *stage)
            .unwrap_or_default()
    }

    fn set(&mut self, id: &Rc<str>, stage: Stage) {
        self.stages.retain(|(own, _)| own != id);
        self.stages.push((id.clone(), stage));
    }

    /// Whether `name` was called since it was last asked.
    fn heard(&mut self, name: &str, calls: usize) -> bool {
        let before = (self.pressed.iter()).find(|(own, _)| &**own == name);
        let new = before.map_or(0, |(_, before)| *before) < calls;
        self.pressed.retain(|(own, _)| &**own != name);
        self.pressed.push((name.into(), calls));
        new
    }
}

fn later(
    host: &Entity<Host>,
    after: Duration,
    id: Rc<str>,
    to: Stage,
    window: &mut Window,
    cx: &mut App,
) {
    let (host, round) = (host.downgrade(), host.read(cx).round);
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(after).await;
            let Some(host) = host.upgrade() else { return };
            let _ = cx.update(|window, cx| {
                host.update(cx, |host, cx| {
                    if host.round == round {
                        host.set(&id, to);
                        cx.notify();
                    }
                });
                window.refresh();
            });
        })
        .detach();
}

fn places(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let Some(renders) = props.renders() else {
        return div().into_any_element();
    };
    let lands = props.raw("lands").and_then(Value::bool).unwrap_or(true);
    let host = window.use_keyed_state((props.id(), "host"), cx, |_, _| Host::default());
    let mut cards = Vec::new();
    lane_cards(renders, &mut cards);
    let ids = ["thread", "outputs"].into_iter().map(Rc::from);
    let ids: Vec<Rc<str>> = ids.chain((0..cards.len()).map(card_id)).collect();
    for id in &ids {
        let calls = props.called(&press_of(id));
        if host.update(cx, |host, _| host.heard(&press_of(id), calls)) {
            host.update(cx, |host, _| host.set(id, Stage::Merging));
            later(&host, TAKEN, id.clone(), Stage::Queued, window, cx);
            if lands {
                later(&host, TAKEN + LANDS, id.clone(), Stage::Merged, window, cx);
            }
        }
    }
    let (land, again) = (props.called("land"), props.called("again"));
    host.update(cx, |host, _| {
        if host.heard("land", land) {
            for (_, stage) in &mut host.stages {
                if *stage == Stage::Queued {
                    *stage = Stage::Merged;
                }
            }
        }
        if host.heard("again", again) {
            host.stages.clear();
            host.round += 1;
        }
    });
    let drawn = said(renders, &cards, host.read(cx));
    let nodes = Node::flatten(&drawn, &props.scope().child("Places"));
    div().children(nodes).into_any_element()
}

fn card_id(at: usize) -> Rc<str> {
    format!("card-{at}").into()
}

/// A merge's press, by what is merged, as the story's own closures tell them apart.
fn press_of(id: &str) -> String {
    format!("merge {id}")
}

fn press(id: &str) -> Value {
    Value::Fn(Rc::new(FnRef {
        name: press_of(id).into(),
        mock: false,
        module: None,
    }))
}

/// `value`'s entries with `changed` in place of its own; one changed to null goes.
fn with(value: &Value, changed: Vec<(&str, Value)>) -> Value {
    let kept = value.entries().unwrap_or_default().iter();
    let kept = kept.filter(|(key, _)| !changed.iter().any(|(own, _)| *own == &**key));
    let mut entries: Vec<_> = kept.cloned().collect();
    let new = changed.iter().filter(|(_, value)| !value.is_null());
    entries.extend(new.map(|(key, value)| (Rc::from(*key), value.clone())));
    Value::object(entries)
}

fn element(like: &Element, props: Value) -> Value {
    Value::Element(Rc::new(Element {
        props,
        ..like.clone()
    }))
}

/// The board's cards as the story starts, each in Needs you.
fn lane_cards(value: &Value, found: &mut Vec<Rc<Element>>) {
    match value {
        Value::Element(one) if &*one.name == "LaneCard" => found.push(one.clone()),
        Value::Element(one) => lane_cards(&one.props, found),
        Value::Array(items) => items.iter().for_each(|item| lane_cards(item, found)),
        Value::Object(entries) => entries.iter().for_each(|(_, item)| lane_cards(item, found)),
        _ => {}
    }
}

/// A board card where its merge stands: Needs you with Merge on its strip, At work, Settled.
fn card(like: &Element, id: &str, stage: Stage) -> Value {
    let ElementKind::Local(Some(renders)) = &like.kind else {
        return Value::Element(Rc::new(like.clone()));
    };
    let Some(board_card) = renders.element() else {
        return Value::Element(Rc::new(like.clone()));
    };
    let (status, word) = match stage {
        Stage::Ready => ("you", "Ready to accept"),
        Stage::Merging => ("running", "Merging"),
        Stage::Queued => ("running", "In the merge queue"),
        Stage::Merged => ("done", "Merged"),
    };
    let next = match (stage, board_card.props.get("next")) {
        (Stage::Ready, Some(Value::Element(merge))) => {
            element(merge, with(&merge.props, vec![("onMerge", press(id))]))
        }
        _ => Value::Null,
    };
    let merge = match stage {
        Stage::Merging => stage.as_str().into(),
        _ => Value::Null,
    };
    element(
        board_card,
        with(
            &board_card.props,
            vec![
                ("status", status.into()),
                ("word", word.into()),
                ("merge", merge),
                ("next", next),
            ],
        ),
    )
}

/// What the story renders, where its host's merges stand.
fn said(value: &Value, cards: &[Rc<Element>], host: &Host) -> Value {
    let all = |items: &[Value]| -> Rc<[Value]> {
        (items.iter()).map(|item| said(item, cards, host)).collect()
    };
    match value {
        Value::Array(items) => Value::Array(all(items)),
        Value::Object(entries) => Value::object(
            (entries.iter())
                .map(|(key, item)| (key.clone(), said(item, cards, host)))
                .collect(),
        ),
        Value::Element(one) => match &*one.name {
            "SmallChange" => {
                let stage = host.of("thread");
                let at = match stage {
                    Stage::Merged => "2026-11-15T17:21:00".into(),
                    _ => Value::Null,
                };
                let merge = Value::object(vec![
                    ("state".into(), stage.as_str().into()),
                    ("at".into(), at),
                ]);
                let given = vec![("merge", merge), ("onMerge", press("thread"))];
                element(one, with(&one.props, given))
            }
            "ChangeSet" => {
                let stage = host.of("outputs");
                let actions = match (stage, one.props.get("actions")) {
                    (Stage::Ready | Stage::Merging, Some(Value::Element(merge))) => {
                        let standing = match stage {
                            Stage::Merging => stage.as_str().into(),
                            _ => Value::Null,
                        };
                        let given = vec![("standing", standing), ("onMerge", press("outputs"))];
                        element(merge, with(&merge.props, given))
                    }
                    _ => Value::Null,
                };
                let state = match stage {
                    Stage::Merging => Stage::Ready,
                    stage => stage,
                };
                let given = vec![("state", state.as_str().into()), ("actions", actions)];
                element(one, with(&one.props, given))
            }
            "BoardColumn" => {
                let lane = one.props.get("lane").and_then(Value::str);
                let here: Vec<Value> = (cards.iter().enumerate())
                    .map(|(at, card)| (card, card_id(at)))
                    .filter(|(_, id)| Some(host.of(id).lane()) == lane)
                    .map(|(like, id)| card(like, &id, host.of(&id)))
                    .collect();
                let count = Value::Number(here.len() as f64);
                let list = match one.props.get("children") {
                    Some(Value::Element(list)) => element(
                        list,
                        with(&list.props, vec![("children", Value::Array(here.into()))]),
                    ),
                    _ => Value::Null,
                };
                element(
                    one,
                    with(&one.props, vec![("count", count), ("children", list)]),
                )
            }
            _ => element(one, said(&one.props, cards, host)),
        },
        other => other.clone(),
    }
}
