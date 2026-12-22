//! What a page holds for assistive technology, as Chromium says it: its accessibility tree, sent whole as the window
//! starts to listen and then by its changes (`ui::AXTreeUpdate`, which CEF writes as JSON), read into the parts the
//! window draws as nodes of its own over the page. In Electron the page was a view of the system's, whose tree the
//! system read itself.
//!
//! Everything here is a page's word, so it is read as untrusted: what isn't what it should be is left out, and a tree
//! that goes round in itself is cut.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::picked::BoxRect;

/// How many parts of a page are said: past it, a page is too long to be drawn as nodes each frame.
const MOST: usize = 4_000;
/// How deep the tree is followed.
const DEEPEST: usize = 200;

/// Whether a control is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    On,
    Off,
    Mixed,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Node {
    role: String,
    children: Vec<i64>,
    container: Option<i64>,
    place: BoxRect,
    /// How far what it holds is scrolled.
    scrolled: (f64, f64),
    name: String,
    /// Its name is only what it holds.
    named_by_contents: bool,
    value: String,
    description: String,
    url: String,
    placeholder: String,
    level: Option<usize>,
    checked: Option<Checked>,
    selected: Option<bool>,
    expanded: Option<bool>,
    disabled: bool,
    read_only: bool,
    ignored: bool,
}

/// A part of a page, as a node over it.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// Its number in the page, the same while it is there.
    pub id: i64,
    /// Its role, as Chromium names it (`button`, `heading`, `staticText`).
    pub role: String,
    pub name: String,
    pub value: String,
    pub description: String,
    pub url: String,
    pub placeholder: String,
    /// A heading's.
    pub level: Option<usize>,
    pub checked: Option<Checked>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub disabled: bool,
    pub read_only: bool,
    /// It has the page's keyboard.
    pub focused: bool,
    /// Where it shows in the page's view, in points.
    pub place: BoxRect,
    pub children: Vec<Part>,
}

/// A page's tree as it stands.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    /// Which tree this is: a frame of another site has its own, which isn't joined to its page's here.
    id: Option<String>,
    root: Option<i64>,
    nodes: HashMap<i64, Node>,
    focused: Option<i64>,
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn place_of(value: &Value) -> Option<BoxRect> {
    let side = |name: &str| value[name].as_f64().filter(|side| side.is_finite());
    Some(BoxRect {
        x: side("x")?,
        y: side("y")?,
        width: side("width")?.max(0.),
        height: side("height")?.max(0.),
    })
}

fn node_of(said: &Value) -> Option<Node> {
    let of = &said["attributes"];
    let states: HashSet<&str> = (said["state"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .filter(|state| !state.is_empty())
        .collect();
    Some(Node {
        role: said["role"].as_str()?.to_owned(),
        children: (said["child_ids"].as_array().into_iter().flatten())
            .filter_map(Value::as_i64)
            .collect(),
        container: said["offset_container_id"].as_i64().filter(|id| *id != 0),
        place: place_of(&said["location"]).unwrap_or_default(),
        scrolled: (
            of["scrollX"].as_f64().unwrap_or(0.),
            of["scrollY"].as_f64().unwrap_or(0.),
        ),
        name: text(&of["name"]),
        named_by_contents: of["nameFrom"] == "contents",
        value: text(&of["value"]),
        description: text(&of["description"]),
        url: text(&of["url"]),
        placeholder: text(&of["placeholder"]),
        level: (of["hierarchicalLevel"].as_u64()).and_then(|level| usize::try_from(level).ok()),
        checked: match of["checkedState"].as_str() {
            Some("true") => Some(Checked::On),
            Some("false") => Some(Checked::Off),
            Some("mixed") => Some(Checked::Mixed),
            _ => None,
        },
        selected: of["selected"].as_bool(),
        expanded: match (states.contains("expanded"), states.contains("collapsed")) {
            (true, _) => Some(true),
            (_, true) => Some(false),
            _ => None,
        },
        disabled: of["restriction"] == "disabled",
        read_only: of["restriction"] == "readOnly",
        ignored: states.contains("ignored") || states.contains("invisible"),
    })
}

impl Tree {
    /// Takes in what the page said of its tree.
    pub fn changed(&mut self, said: &str) {
        let Ok(said) = serde_json::from_str::<Value>(said) else {
            return;
        };
        let id = said["ax_tree_id"].as_str();
        for update in said["updates"].as_array().into_iter().flatten() {
            let data = &update["tree_data"];
            // A tree not heard of that names no root is a frame's within the page.
            let root = update["root_id"].as_i64().filter(|root| *root != 0);
            if self.id.as_deref() != id {
                let main = data["focused_tree_id"].as_str() == id || self.id.is_none();
                if root.is_none() || !main {
                    continue;
                }
                *self = Tree {
                    id: id.map(str::to_owned),
                    ..Tree::default()
                };
            }
            if let Some(gone) = update["node_id_to_clear"].as_i64().filter(|id| *id != 0) {
                self.forget(gone);
            }
            for one in update["nodes"].as_array().into_iter().flatten() {
                if let (Some(id), Some(node)) = (one["id"].as_i64(), node_of(one)) {
                    let was = self.nodes.insert(id, node);
                    let kept: HashSet<i64> = self.nodes[&id].children.iter().copied().collect();
                    for child in was.map(|was| was.children).unwrap_or_default() {
                        if !kept.contains(&child) {
                            self.forget(child);
                        }
                    }
                }
            }
            if root.is_some() {
                self.root = root;
            }
            if let Some(focused) = data["focus_id"].as_i64() {
                self.focused = Some(focused);
            }
        }
    }

    /// Takes in where the page said its parts are now; whether it said only that something scrolled, whose parts' places
    /// Chromium leaves out: the tree is to be asked for again.
    pub fn moved(&mut self, said: &str) -> bool {
        let Ok(Value::Array(said)) = serde_json::from_str::<Value>(said) else {
            return false;
        };
        for one in &said {
            let new = &one["new_location"];
            if one["ax_tree_id"].as_str() != self.id.as_deref() {
                continue;
            }
            if let (Some(node), Some(place)) = (
                one["id"].as_i64().and_then(|id| self.nodes.get_mut(&id)),
                place_of(&new["bounds"]),
            ) {
                node.place = place;
                node.container = new["offset_container_id"].as_i64().filter(|id| *id != 0);
            }
        }
        said.is_empty()
    }

    /// Lets go of a node no longer in the tree, and of what it held.
    fn forget(&mut self, id: i64) {
        let mut going = vec![id];
        while let Some(id) = going.pop() {
            // One moved elsewhere comes back with the node it is under now, later in the same words.
            if let Some(node) = self.nodes.remove(&id) {
                going.extend(node.children);
            }
        }
    }

    /// Where a node is in the page's view: through each it is placed in, less how far that is scrolled.
    fn at(&self, node: &Node) -> BoxRect {
        let mut place = node.place;
        let mut within = node.container;
        for _ in 0..DEEPEST {
            let Some(outer) = within.and_then(|id| self.nodes.get(&id)) else {
                break;
            };
            place.x += outer.place.x - outer.scrolled.0;
            place.y += outer.place.y - outer.scrolled.1;
            within = outer.container;
        }
        place
    }

    /// The page as its parts: what Chromium marks as nothing for assistive technology gives way to what it holds.
    pub fn parts(&self) -> Option<Part> {
        let root = self.root?;
        let mut left = MOST;
        let mut seen = HashSet::new();
        self.part(root, 0, &mut left, &mut seen).into_iter().next()
    }

    fn part(&self, id: i64, depth: usize, left: &mut usize, seen: &mut HashSet<i64>) -> Vec<Part> {
        let Some(node) = self.nodes.get(&id) else {
            return Vec::new();
        };
        if depth > DEEPEST || !seen.insert(id) {
            return Vec::new();
        }
        // The runs a line of words is drawn in say nothing the words don't.
        if node.role == "inlineTextBox" {
            return Vec::new();
        }
        let children = |left: &mut usize, seen: &mut HashSet<i64>| -> Vec<Part> {
            (node.children.iter())
                .flat_map(|child| self.part(*child, depth + 1, left, seen))
                .collect()
        };
        if node.ignored || (node.role == "genericContainer" && node.name.is_empty()) {
            return children(left, seen);
        }
        if *left == 0 {
            return Vec::new();
        }
        *left -= 1;
        let mut children = children(left, seen);
        // Words that are its name already aren't said again; nor is what a field holds, which is its value.
        if node.named_by_contents || !node.value.is_empty() {
            children.retain(|child| child.role != "staticText");
        }
        vec![Part {
            id,
            role: node.role.clone(),
            name: node.name.clone(),
            value: node.value.clone(),
            description: node.description.clone(),
            url: node.url.clone(),
            placeholder: node.placeholder.clone(),
            level: node.level,
            checked: node.checked,
            selected: node.selected,
            expanded: node.expanded,
            disabled: node.disabled,
            read_only: node.read_only,
            focused: self.focused == Some(id),
            place: self.at(node),
            children,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A form as CEF 158 says one, cut to what is read of it.
    fn form() -> String {
        json!({
            "ax_tree_id": "T1",
            "updates": [{
                "root_id": 3,
                "tree_data": { "focus_id": 3, "focused_tree_id": "T1" },
                "nodes": [
                    { "id": 3, "role": "rootWebArea", "child_ids": [4], "offset_container_id": 0, "state": ["focusable", ""],
                      "attributes": { "name": "Form", "scrollY": 0 }, "location": { "x": 0, "y": 0, "width": 300, "height": 200 } },
                    { "id": 4, "role": "genericContainer", "child_ids": [6, 2, 17, 18, 20], "offset_container_id": 3,
                      "state": ["ignored"], "attributes": {}, "location": { "x": 8, "y": 21, "width": 269, "height": 213 } },
                    { "id": 6, "role": "heading", "child_ids": [7], "offset_container_id": 3, "state": [],
                      "attributes": { "name": "A form", "nameFrom": "contents", "hierarchicalLevel": 1 },
                      "location": { "x": 8, "y": 21, "width": 269, "height": 37 } },
                    { "id": 7, "role": "staticText", "offset_container_id": 3, "state": [],
                      "attributes": { "name": "A form", "nameFrom": "contents" }, "location": { "x": 8, "y": 21, "width": 97, "height": 36 } },
                    { "id": 2, "role": "textField", "child_ids": [15], "offset_container_id": 3, "state": ["editable", "focusable"],
                      "attributes": { "name": "Name", "value": "Ada" }, "location": { "x": 50, "y": 115, "width": 185, "height": 21 } },
                    { "id": 15, "role": "genericContainer", "child_ids": [16], "offset_container_id": 2, "state": ["editable"],
                      "attributes": {}, "location": { "x": 4, "y": 3, "width": 177, "height": 15 } },
                    { "id": 16, "role": "staticText", "offset_container_id": 15, "state": ["editable"],
                      "attributes": { "name": "Ada" }, "location": { "x": 0, "y": 0, "width": 24, "height": 15 } },
                    { "id": 17, "role": "checkBox", "offset_container_id": 3, "state": ["focusable"],
                      "attributes": { "name": "Agree", "checkedState": "true" }, "location": { "x": 239, "y": 117, "width": 13, "height": 13 } },
                    { "id": 18, "role": "button", "offset_container_id": 3, "state": [],
                      "attributes": { "name": "Send", "restriction": "disabled" }, "location": { "x": 8, "y": 136, "width": 47, "height": 21 } },
                    { "id": 20, "role": "genericContainer", "child_ids": [21], "offset_container_id": 3, "state": [],
                      "attributes": { "scrollY": 50 }, "location": { "x": 8, "y": 157, "width": 269, "height": 60 } },
                    { "id": 21, "role": "paragraph", "child_ids": [22], "offset_container_id": 20, "state": [],
                      "attributes": {}, "location": { "x": 0, "y": 100, "width": 254, "height": 18 } },
                    { "id": 22, "role": "staticText", "offset_container_id": 20, "state": [],
                      "attributes": { "name": "Below" }, "location": { "x": 0, "y": 100, "width": 40, "height": 18 } },
                ],
            }],
        })
        .to_string()
    }

    /// Each part, indented by how deep it is.
    fn outline(part: &Part) -> Vec<String> {
        let mut lines = vec![format!("{} “{}”", part.role, part.name)];
        for child in &part.children {
            lines.extend(outline(child).into_iter().map(|line| format!("  {line}")));
        }
        lines
    }

    fn tree() -> Tree {
        let mut tree = Tree::default();
        tree.changed(&form());
        tree
    }

    fn part(tree: &Tree, id: i64) -> Option<Part> {
        fn find(part: Part, id: i64) -> Option<Part> {
            if part.id == id {
                return Some(part);
            }
            part.children.into_iter().find_map(|child| find(child, id))
        }
        find(tree.parts()?, id)
    }

    #[test]
    fn a_page_is_its_parts_without_its_boxes_or_words_said_twice() {
        assert_eq!(
            outline(&tree().parts().unwrap()),
            [
                "rootWebArea “Form”",
                "  heading “A form”",
                "  textField “Name”",
                "  checkBox “Agree”",
                "  button “Send”",
                "  paragraph “”",
                "    staticText “Below”",
            ]
        );
        let (field, agree, send) = (part(&tree(), 2), part(&tree(), 17), part(&tree(), 18));
        assert_eq!(field.unwrap().value, "Ada");
        assert_eq!(agree.unwrap().checked, Some(Checked::On));
        assert!(send.unwrap().disabled);
        assert_eq!(part(&tree(), 6).unwrap().level, Some(1));
    }

    #[test]
    fn a_part_is_where_it_shows_scrolled_with_what_holds_it() {
        // 157 down the page, 100 down its box, which is scrolled by 50.
        let below = part(&tree(), 21).unwrap().place;
        assert_eq!((below.x, below.y), (8., 207.));
    }

    #[test]
    fn a_change_replaces_its_nodes_and_lets_go_of_what_went() {
        let mut tree = tree();
        tree.changed(
            &json!({ "ax_tree_id": "T1", "updates": [
                { "tree_data": { "focus_id": 2, "focused_tree_id": "T1" }, "nodes": [
                    { "id": 2, "role": "textField", "child_ids": [], "offset_container_id": 3, "state": [],
                      "attributes": { "name": "Name", "value": "Bob" }, "location": { "x": 50, "y": 81, "width": 185, "height": 21 } },
                    { "id": 4, "role": "genericContainer", "child_ids": [2, 17, 18, 20], "offset_container_id": 3,
                      "state": ["ignored"], "attributes": {}, "location": { "x": 8, "y": 21, "width": 269, "height": 179 } },
                ] },
            ] })
            .to_string(),
        );
        let field = part(&tree, 2).unwrap();
        assert_eq!((&*field.value, field.focused), ("Bob", true));
        assert_eq!(part(&tree, 6), None, "the heading went");
        assert!(!tree.nodes.contains_key(&7), "and its words with it");
    }

    #[test]
    fn places_move_by_themselves_and_a_scroll_asks_for_the_tree_again() {
        let mut tree = tree();
        let moved = json!([{ "ax_tree_id": "T1", "id": 18, "new_location": {
            "bounds": { "x": 8, "y": 102, "width": 47, "height": 21 }, "offset_container_id": 3 } }]);
        assert!(!tree.moved(&moved.to_string()));
        assert_eq!(part(&tree, 18).unwrap().place.y, 102.);
        assert!(tree.moved("[]"));
    }

    #[test]
    fn another_frames_tree_and_words_that_arent_a_tree_change_nothing() {
        let mut tree = tree();
        let before = tree.parts();
        tree.changed(
            &json!({ "ax_tree_id": "T2", "updates": [{ "root_id": 1, "tree_data": { "focused_tree_id": "T1" }, "nodes": [
                { "id": 3, "role": "rootWebArea", "attributes": { "name": "An ad" } }] }] })
            .to_string(),
        );
        tree.changed("not json");
        tree.changed(r#"{ "updates": 4 }"#);
        assert_eq!(tree.parts(), before);
        // A node that holds itself is said once.
        tree.changed(
            &json!({ "ax_tree_id": "T1", "updates": [{ "nodes": [
                { "id": 21, "role": "paragraph", "child_ids": [21, 3], "attributes": {} }] }] })
            .to_string(),
        );
        assert!(tree.parts().is_some());
    }
}
