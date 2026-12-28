//! OpenCode's file edited in place, the bytes and the modes it is left with (`packages/runtime/tests/agents/tools/
//! inPlaceVectors.test.ts`), and what the TypeScript would write into and this doesn't.

use std::fs;
use std::path::Path;

use althar_agents::servers::keepers::{Keeps, keeper_of};
use althar_agents::servers::{NotWritten, SyncedAgent, edit_in_place};
use serde_json::{Value, json};

use super::{cases, held, text};
use crate::tree::{staged, tree_of};

const FILE: &str = "config/opencode/opencode.json";

fn edit(path: &Path, name: &str, value: &Value) -> Result<(), NotWritten> {
    let Keeps::File { under, fresh, .. } = keeper_of(SyncedAgent::OpenCode).keeps else {
        panic!("OpenCode's file is edited in place");
    };
    let value = (!value.is_null()).then_some(value);
    edit_in_place(path, under, fresh, name, value)
}

fn left(input: &Value) -> Value {
    let one = json!({ FILE: input["text"] });
    let tree = input.get("tree");
    let (_folder, root) = staged(tree.unwrap_or(&one));
    let done = edit(&root.join(FILE), text(input, "name"), &input["value"]);
    let left = match tree {
        Some(_) => tree_of(&root),
        None => fs::read_to_string(root.join(FILE))
            .expect("the file")
            .into(),
    };
    match done {
        Ok(()) => json!({ "left": left }),
        Err(NotWritten::Io(_)) => json!({ "refused": "the system", "left": left }),
        Err(refused) => json!({ "refused": refused.to_string(), "left": left }),
    }
}

#[test]
fn a_file_is_left_byte_for_byte_as_the_typescript_leaves_it() {
    let all = cases(include_str!("../../vectors/inPlace.json"));
    held(&all, all.iter().map(|case| left(&case["input"])));
}

#[test]
fn a_file_that_isnt_json_is_never_written() {
    let bytes = "//8=";
    for (what, entry) in [
        ("nothing", json!("")),
        ("cut short", json!("{\"mcp\":{\"a\":1}")),
        ("two values", json!("{} {}")),
        ("a comment between two digits", json!("{\"a\":1/**/2}")),
        ("a comma alone", json!("{,}")),
        ("a merge half done", json!("{\n<<<<<<< ours\n\"mcp\":{}\n}")),
        ("bytes that are no text", json!({ "bytes": bytes })),
    ] {
        let tree = json!({ FILE: entry });
        let (_folder, root) = staged(&tree);
        let was = tree_of(&root);
        for value in [json!({ "command": ["a"] }), Value::Null] {
            let done = edit(&root.join(FILE), "a", &value);
            assert!(
                matches!(done, Err(NotWritten::Unreadable(_))),
                "{what}: {done:?}"
            );
            assert_eq!(tree_of(&root), was, "{what}");
        }
    }
}

#[test]
fn what_is_no_file_is_left_as_it_is() {
    // A device, which would be read for good, and a link that goes round.
    for link in ["/dev/zero", "opencode.json"] {
        let (_folder, root) = staged(&json!({ FILE: { "link": link } }));
        let was = tree_of(&root);
        let done = edit(&root.join(FILE), "a", &json!({}));
        assert!(matches!(done, Err(NotWritten::Io(_))), "{link}: {done:?}");
        assert_eq!(tree_of(&root), was, "{link}");
    }
}
