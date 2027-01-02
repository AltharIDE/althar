//! The foot's terminals drawn on the store's shells: what the shell printed before and since is on the terminal, the
//! size it is drawn at starts its shell, and what is typed goes to it.

#![cfg(feature = "views")]

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::{
    HeardEvent, HeardEventTerminals, ShownTerminal, TerminalChunk, TerminalChunkData,
};
use althar_kit_chrome::terminal_view::TerminalView;
use althar_window::features::foot::store::{Attach, FootStore};
use althar_window::features::foot::terminals::Terminals;
use althar_window::state::Saved;
use gpui_kit::{
    Context, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, px,
    size,
};
use serde_json::json;

use support::opened;

struct Shown(Terminals, String);

impl Render for Shown {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.0.session(&self.1, cx);
        div().size_full().child(
            TerminalView::new("terminal", session)
                .auto_focus(true)
                .h_full(),
        )
    }
}

fn data(text: &str) -> TerminalChunk {
    TerminalChunk::Data(TerminalChunkData {
        data: text.into(),
        ..Default::default()
    })
}

type Prints = Rc<RefCell<Vec<Rc<dyn Fn(TerminalChunk)>>>>;

#[gpui_kit::test]
fn a_terminal_is_its_shells(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        althar_kit::init(cx);
    });
    let opened = opened();
    opened.calls.answer("ListLaunches", |_| Ok(json!([])));
    opened.calls.answer("ListTerminals", |_| Ok(json!([])));
    for tag in ["WriteTerminal", "ResizeTerminal"] {
        opened.calls.accept(tag);
    }
    let prints: Prints = Rc::default();
    let attaching = prints.clone();
    let attach: Attach = Rc::new(move |_, on| {
        attaching.borrow_mut().push(on);
        Box::new(())
    });
    let saved = Saved::in_memory();
    let store = FootStore::new(
        &opened.scope,
        opened.calls.calls(),
        &saved,
        "proj_1",
        attach,
    );
    store.heard(&HeardEvent::Terminals(HeardEventTerminals {
        project_id: "proj_1".into(),
        terminals: vec![ShownTerminal {
            id: "term_1".into(),
            project_id: "proj_1".into(),
            ..Default::default()
        }],
        ..Default::default()
    }));
    // Printed before it is drawn.
    store.session_of("term_1");
    let print = prints.borrow()[0].clone();
    print(data("one\r\n"));

    let terminals = Terminals::new(store.clone(), Rc::new(|_, _, _| {}));
    let shown = terminals.clone();
    let (_, cx) = cx.add_window_view(|_, _| Shown(shown, "term_1".into()));
    cx.simulate_resize(size(px(620.), px(210.)));
    cx.run_until_parked();
    print(data("two"));
    cx.run_until_parked();
    let terminal = cx.update(|_, cx| terminals.terminal("term_1", cx));
    assert_eq!(terminal.rows()[..2], ["one", "two"]);
    assert_eq!(
        store.printed("term_1"),
        "",
        "what is drawn isn't kept twice"
    );

    let (cols, rows) = terminal.size();
    cx.simulate_input("ls");
    cx.simulate_keystrokes("enter");
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("ResizeTerminal").last(),
        Some(&json!({ "id": "term_1", "cols": cols, "rows": rows }))
    );
    let typed: String = (opened.calls.made_of("WriteTerminal").iter())
        .map(|call| call["data"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(typed, "ls\r");
}
