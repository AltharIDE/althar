//! `thread/Shell`: `<ThreadShellProvider value={{ code }}>{children}</ThreadShellProvider>`.
//!
//! A story's host gives its parts what it finds as functions (`useFound`), which the export keeps only as names; what
//! they found is the story's own, read here from the fixtures it named.

use std::{collections::HashMap, rc::Rc};

use althar_kit_reads::{
    code::{CodePeek, CodeRead, CodeWhere, FoundCode, WhereKind},
    shell::{CodeShell, FoundNames, ThreadShell, ThreadShellProvider},
};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, SharedString, Window, div,
};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/Shell/Shell.tsx",
        "ThreadShellProvider",
        provider,
    );
}

/// What `thread-code--in-a-message`'s host finds its names name (`Code.stories.tsx`' `FOUND`).
fn found_in_a_message() -> FoundNames {
    let fixtures: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/fixtures/thread/code.json"))
            .expect("the code fixtures");
    let of = |key: &str| -> FoundCode {
        serde_json::from_value(fixtures[key].clone()).expect("a found code")
    };
    HashMap::from([
        ("src/refunds/limits.ts:22-33".into(), of("limitsFound")),
        ("checkRefundLimit".into(), of("limitFn")),
        (
            "docs/decisions/012-refund-limits.md".into(),
            of("decisionFound"),
        ),
        ("src/refund/limit.ts".into(), of("limitsMissing")),
    ])
}

fn provider(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut shell = ThreadShell::default();
    if let Some(code) = props.at("value").and_then(|value| value.at("code")) {
        let in_a_message = props.story() == "thread-code--in-a-message";
        let found: Option<Rc<FoundNames>> = in_a_message.then(|| Rc::new(found_in_a_message()));
        // what is open beside, as the story's own state keeps it
        let opened = window.use_keyed_state(
            ElementId::NamedChild(std::sync::Arc::new(props.id()), "opened".into()),
            cx,
            |_, _| None::<SharedString>,
        );
        let (open_call, close_call) = (code.handler("open"), code.handler("close"));
        let (opening, closing) = (opened.clone(), opened.clone());
        shell.code = Some(Rc::new(CodeShell {
            found: Rc::new(move |_, _, _| found.clone()),
            // the story's peek: `<CodePeek found where={TASK} read={limitsRead} onBeside onGo />`
            peek: Rc::new(move |found, from, _, _| match in_a_message {
                true => {
                    let fixtures: serde_json::Value = serde_json::from_str(include_str!(
                        "../../../data/fixtures/thread/code.json"
                    ))
                    .expect("the code fixtures");
                    let read: CodeRead =
                        serde_json::from_value(fixtures["limitsRead"].clone()).expect("a read");
                    let id = from.cloned().unwrap_or_else(|| "peek".into());
                    CodePeek::new(
                        ElementId::NamedChild(std::sync::Arc::new(id), "peek".into()),
                        found.clone(),
                        |_, _, _| {},
                    )
                    .place(Some(CodeWhere {
                        kind: WhereKind::Task,
                        branch: "althar/refund-rate-limits".into(),
                        said: None,
                    }))
                    .read(Some(read))
                    .on_beside(|_, _| {})
                    .into_any_element()
                }
                false => div().into_any_element(),
            }),
            open: Rc::new(move |found, _, _, cx| {
                if let Some(call) = &open_call {
                    call.call((found.name().to_string(),));
                }
                opening.update(cx, |opened, _| {
                    *opened = Some(althar_kit_reads::code::code_key(found))
                });
            }),
            open_by_name: None,
            open_in_editor: None,
            opened: opened.read(cx).clone(),
            close: Some(Rc::new(move |_, cx| {
                if let Some(call) = &close_call {
                    call.call(());
                }
                closing.update(cx, |opened, _| *opened = None);
            })),
        }));
    }
    if let Some(value) = props.at("value") {
        // a canvas's line is pressed (`openCanvas`), and the canvas open beside the conversation (`openedCanvas`)
        if let Some(open) = value.handler("openCanvas") {
            shell.open_canvas = Some(Rc::new(move |canvas, _, _| {
                open.call((serde_json::json!({
                    "canvasId": canvas.canvas_id.to_string(),
                    "name": canvas.name.to_string(),
                    "title": canvas.title.to_string(),
                    "kind": format!("{:?}", canvas.kind).to_lowercase(),
                    "version": canvas.version,
                }),));
            }));
        }
        shell.opened_canvas = value.get::<SharedString>("openedCanvas");
    }
    // A context wraps nothing of its own: where its one child is an HTML element, that element is the story's own,
    // with its own width (`maxWidth: 560`), as the web's root is.
    let nodes = props.nodes("children");
    let own = nodes.len() == 1 && nodes[0].element().is_some_and(|element| element.is_html());
    let mut children = props.children();
    match own {
        true => ThreadShellProvider::new(shell, children.remove(0)).into_any_element(),
        false => ThreadShellProvider::new(shell, div().children(children)).into_any_element(),
    }
}
