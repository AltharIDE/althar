//! `thread/Code`: `<CodePeek found where? read? onBeside? editor? onGo />`.

use std::rc::Rc;

use althar_kit_reads::code::{CodePeek, CodeRead, CodeWhere, Editor, FoundCode};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Code/CodeView.tsx", "CodePeek", peek);
}

fn peek(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let found: FoundCode = props.get("found").expect("a peek's found code");
    let go = props.handler("onGo");
    let mut peek = CodePeek::new(props.id(), found, move |path, _, _| {
        if let Some(go) = &go {
            go.call((path.to_owned(),));
        }
    })
    .place(props.get::<CodeWhere>("where"));
    if props.raw("read").is_some() {
        peek = peek.read(props.get::<Option<CodeRead>>("read").flatten());
    }
    if let Some(beside) = props.handler("onBeside") {
        peek = peek.on_beside(move |_, _| beside.call(()));
    }
    if let Some(editor) = props.at("editor") {
        let open = editor.handler("onOpen");
        peek = peek.editor(Editor {
            name: editor.get::<SharedString>("name").unwrap_or_default(),
            on_open: Rc::new(move |_, _| {
                if let Some(open) = &open {
                    open.call(());
                }
            }),
        });
    }
    peek.into_any_element()
}
