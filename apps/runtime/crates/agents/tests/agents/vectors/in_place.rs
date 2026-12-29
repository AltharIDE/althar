//! OpenCode's file edited in place, the bytes and the modes it is left with (`packages/runtime/tests/agents/tools/
//! inPlaceVectors.test.ts`), or left as it was where it isn't one Althar can write.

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
        Err(refused) => {
            let said = refused.to_string();
            json!({ "refused": said.replace(&*root.to_string_lossy(), "<root>"), "left": left })
        }
    }
}

/// An only entry taken out with a comma after it: the TypeScript leaves `{ , }`, which its agent can't read.
const ALONE: &str = r#"{"mcp":{"a":1,},}"#;

#[test]
fn a_file_is_left_byte_for_byte_as_the_typescript_leaves_it() {
    let mut all = cases(include_str!("../../vectors/inPlace.json"));
    let broken = |case: &Value| {
        case["input"]["text"] == ALONE
            && case["output"]["left"] == "{\n  \"mcp\": {\n    ,\n  },\n}"
    };
    let was = all.len();
    all.retain(|case| !broken(case));
    assert_eq!(was - all.len(), 1, "the one the TypeScript breaks");
    assert_eq!(
        left(&json!({ "text": ALONE, "name": "a", "value": null })),
        json!({ "left": "{\n  \"mcp\": {},\n}" })
    );
    held(&all, all.iter().map(|case| left(&case["input"])));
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
