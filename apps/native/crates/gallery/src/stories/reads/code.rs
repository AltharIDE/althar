//! `thread/Code`: `<CodePeek found where? read? onBeside? editor? onGo />`.

use std::rc::Rc;

use althar_kit_reads::{
    code::{CodeMode, CodePanel, CodePeek, CodeRead, CodeWhere, Editor, FoundCode, Nav},
    diff::DiffLine,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Code/CodeView.tsx", "CodePeek", peek);
    registry.component("src/thread/Code/CodeView.tsx", "CodePanel", panel);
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

/// `<CodePanel found where? mode onMode read? change? compact? onGo onClose onBack? />`.
fn panel(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let found: FoundCode = props.get("found").expect("a panel's found code");
    let mode = props.get::<CodeMode>("mode").unwrap_or(CodeMode::Now);
    let (on_mode, go, close) = (
        props.handler("onMode"),
        props.handler("onGo"),
        props.handler("onClose"),
    );
    let mut panel = CodePanel::new(
        props.id(),
        found,
        mode,
        move |mode, _, _| {
            if let Some(on_mode) = &on_mode {
                on_mode.call((mode.value(),));
            }
        },
        move |path, _, _| {
            if let Some(go) = &go {
                go.call((path.to_owned(),));
            }
        },
        move |_, _| {
            if let Some(close) = &close {
                close.call(());
            }
        },
    )
    .place(props.get::<CodeWhere>("where"))
    .compact(props.bool("compact"));
    if props.raw("read").is_some() {
        panel = panel.read(props.get::<Option<CodeRead>>("read").flatten());
    }
    if props.raw("change").is_some() {
        panel = panel.change(props.get::<Option<Vec<DiffLine>>>("change").flatten());
    }
    if let Some(back) = props.handler("onBack") {
        panel = panel.on_back(move |_, _| back.call(()));
    }
    if let Some(nav) = props.at("nav") {
        let step = nav.handler("onStep");
        panel = panel.nav(Nav {
            at: nav.get("at").unwrap_or(1),
            of: nav.get("of").unwrap_or(1),
            on_step: Rc::new(move |by, _, _| {
                if let Some(step) = &step {
                    step.call((by,));
                }
            }),
        });
    }
    panel.into_any_element()
}
