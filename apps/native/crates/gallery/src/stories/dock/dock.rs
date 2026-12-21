//! `dock/Dock`: the stories' own `Docked`, the dock beside the board at its width (420px, the window's height, at
//! its right), holding the peek its `peek` arg names, each made from the fixtures the stories file imports.

use althar_kit_dock::{
    AcceptPeek, AcceptPeekProps, CallPeek, CallPeekProps, Dock, ListPeek, ListPeekProps,
    ListSection, SettledPeek, WorkPeek, WorkPeekProps,
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div, px, relative,
};
use serde::de::DeserializeOwned;

use crate::{
    data::Data,
    tree::{Props, Registry},
};

const STORIES: &str = "src/dock/Dock/Dock.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.local(STORIES, "Docked", docked);
}

thread_local! {
    static DATA: Data = Data::new();
}

/// A fixture the stories file imports, read as `T`.
fn fixture<T: DeserializeOwned>(props: &Props, reference: &str) -> T {
    let value = DATA
        .with(|data| data.fixture(reference))
        .expect("the dock's fixtures are exported");
    Props::new(&value, props.scope().clone()).de::<T>()
}

fn docked(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let id = props.id();
    // `height: 100vh`.
    let height = props.frame().viewport.height;
    let close = props.handler("onClose");
    let frame = |name: &'static str, sub: Option<&'static str>, body: AnyElement, call: bool| {
        let close = close.clone();
        let mut dock = Dock::new(id.clone(), name, name, move |_, _| {
            if let Some(close) = &close {
                close.call(());
            }
        })
        .call(call)
        .child(body);
        if let Some(sub) = sub {
            dock = dock.sub_line(sub);
        }
        div()
            .grid()
            .w(px(420.))
            .h(height)
            .ml_auto()
            .child(dock)
            .into_any_element()
    };
    let peek = (id.clone(), "peek");
    match props.str("peek").unwrap_or("call") {
        "accept" => frame(
            "Ready to accept",
            Some("task 416 · 9m ago"),
            AcceptPeek::new(peek, fixture::<AcceptPeekProps>(props, "work/dock#/ACCEPT"))
                .on_accept(|_, _| {})
                .on_send_back(|_, _, _| {})
                .into_any_element(),
            true,
        ),
        "work" => {
            let mut work = WorkPeekProps {
                title: "Repair token refresh on privilege change".into(),
                note: Some(
                    "The security review was added after the graph touched authentication files."
                        .into(),
                ),
                ..WorkPeekProps::default()
            };
            work.steps = fixture(props, "home/chrome#/STEPS_418");
            work.lead = Some(fixture(props, "world/models#/OPUS"));
            frame(
                "418",
                Some("ch/418-token-refresh · 6m"),
                WorkPeek::new(peek, work).into_any_element(),
                false,
            )
        }
        "waiting" => frame(
            "429",
            Some("no branch · queued 40m"),
            WorkPeek::new(
                peek,
                WorkPeekProps {
                    title: "Sign webhook v2 payloads with rotating keys".into(),
                    waiting: Some("Starts when 419 merges".into()),
                    ..WorkPeekProps::default()
                },
            )
            .into_any_element(),
            false,
        ),
        "settled" => frame(
            "414",
            Some("Merged · 3h ago"),
            SettledPeek::new(
                peek,
                "Add idempotency keys to the refund endpoint",
                Some("PR 1184 · 2 review rounds".into()),
            )
            .into_any_element(),
            false,
        ),
        "knowledge" => {
            let sections = vec![
                ListSection {
                    label: Some("Notes".into()),
                    entries: fixture(props, "home/chrome#/NOTES_KEPT"),
                },
                ListSection {
                    label: Some("Seen in tasks".into()),
                    entries: fixture(props, "home/chrome#/NOTES_SEEN"),
                },
            ];
            let list = ListPeek::new(
                peek,
                ListPeekProps {
                    about: Some("Held by the project. Every task starts with its notes, and adds what it saw.".into()),
                    sections,
                },
            )
            .action(
                div().flex().child(althar_kit::primitives::ActionButton::new((id.clone(), "full"), "Open knowledge full size").kbd("⇧K")),
            )
            .on_open(|_, _, _| {});
            frame("Knowledge", None, list.into_any_element(), false)
        }
        "artifacts" => {
            let list = ListPeek::new(
                peek,
                ListPeekProps {
                    about: Some(
                        "What tasks wrote that is worth keeping, and isn’t in the repository."
                            .into(),
                    ),
                    sections: vec![ListSection {
                        label: None,
                        entries: fixture(props, "home/chrome#/ARTIFACTS"),
                    }],
                },
            )
            .on_open(|_, _, _| {});
            frame("Artifacts", None, list.into_any_element(), false)
        }
        _ => frame(
            "Decision",
            Some("Repair · task 418 · 18m ago"),
            CallPeek::new(peek, fixture::<CallPeekProps>(props, "work/dock#/CALL"))
                .on_record(|_, _, _| {})
                .into_any_element(),
            true,
        ),
    }
}
