//! What the code tests share: the person's choice of editor, and the files a thread's names are found to be.
#![allow(dead_code)]

use std::cell::RefCell;

use althar_contract::CodeFound;
use althar_window::shared::code::open_in::EditorChoice;
use serde_json::{Value, json};

/// Which editor files open in, as the person's preferences say, and each time it was changed.
#[derive(Default)]
pub struct Choice {
    pub editor: RefCell<Option<String>>,
    pub set: RefCell<Vec<String>>,
}

impl EditorChoice for Choice {
    fn editor(&self) -> Option<String> {
        self.editor.borrow().clone()
    }

    fn set_editor(&self, editor: &str) {
        *self.editor.borrow_mut() = Some(editor.to_owned());
        self.set.borrow_mut().push(editor.to_owned());
    }
}

pub fn found(value: Value) -> CodeFound {
    serde_json::from_value(value).expect("a found the wire has")
}

/// `retry` of the TS tests: a file named with its line, that the task changed.
pub fn retry() -> Value {
    json!({
        "kind": "file", "name": "src/retry.ts:2", "path": "src/retry.ts", "line": 2, "byName": false,
        "bytes": 40, "lines": 3, "content": "text", "changed": { "add": 3, "del": 0 }, "since": null,
    })
}

pub fn task_place() -> Value {
    json!({ "kind": "task", "repositories": [{ "slug": "kestrel", "name": "kestrel", "branch": "althar/add-a-retry" }] })
}
