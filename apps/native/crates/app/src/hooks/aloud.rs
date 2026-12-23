//! `aloud`: all that a screen reader is given of the window, in the order it is read, as `e2e/driver/readAloud.ts` holds
//! it to what Electron's page gives. From GPUI's own tree, which is what goes to the system, not the elements the kit
//! observes.

use std::collections::HashMap;

use gpui_kit::accesskit::{AriaCurrent, HasPopup, Live, Node, NodeId, Toggled, TreeUpdate};
use gpui_kit::{AnyWindowHandle, AsyncApp};
use serde_json::{Value, json};

pub fn read(window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<Value, String> {
    let tree = cx
        .update(|cx| window.update(cx, |_, window, cx| window.read_accessibility_tree(cx)))
        .map_err(|_| "the window has closed".to_owned())?
        .ok_or("no tree was given")?;
    Ok(json!({ "nodes": in_order(&tree) }))
}

/// Each node with how deep it is, what holds it before it.
fn in_order(tree: &TreeUpdate) -> Vec<Value> {
    let nodes: HashMap<NodeId, &Node> = tree.nodes.iter().map(|(id, node)| (*id, node)).collect();
    let Some(root) = tree.tree.as_ref().map(|tree| tree.root) else {
        return Vec::new();
    };
    let mut said = Vec::new();
    let mut left = vec![(root, 0)];
    while let Some((id, depth)) = left.pop() {
        let Some(node) = nodes.get(&id) else {
            continue;
        };
        said.push(said_of(node, depth, id == tree.focus));
        left.extend(
            node.children()
                .iter()
                .rev()
                .map(|child| (*child, depth + 1)),
        );
    }
    said
}

fn said_of(node: &Node, depth: usize, focused: bool) -> Value {
    let popup = node.has_popup().map(|popup| match popup {
        HasPopup::Menu => "menu",
        HasPopup::Listbox => "listbox",
        HasPopup::Tree => "tree",
        HasPopup::Grid => "grid",
        HasPopup::Dialog => "dialog",
    });
    let current = node.aria_current().and_then(|current| match current {
        AriaCurrent::False => None,
        AriaCurrent::True => Some("true"),
        AriaCurrent::Page => Some("page"),
        AriaCurrent::Step => Some("step"),
        AriaCurrent::Location => Some("location"),
        AriaCurrent::Date => Some("date"),
        AriaCurrent::Time => Some("time"),
    });
    let live = node.live().and_then(|live| match live {
        Live::Off => None,
        Live::Polite => Some("polite"),
        Live::Assertive => Some("assertive"),
    });
    let toggled = node.toggled().map(|toggled| match toggled {
        Toggled::True => "true",
        Toggled::False => "false",
        Toggled::Mixed => "mixed",
    });
    json!({
        "depth": depth,
        "role": format!("{:?}", node.role()),
        "name": node.label(),
        "description": node.description(),
        "value": node.value(),
        "number": node.numeric_value(),
        "toggled": toggled,
        "selected": node.is_selected(),
        "expanded": node.is_expanded(),
        "disabled": node.is_disabled(),
        "modal": node.is_modal(),
        "invalid": node.invalid().is_some(),
        "readOnly": node.is_read_only(),
        "required": node.is_required(),
        "level": node.level(),
        "popup": popup,
        "current": current,
        "live": live,
        "keys": node.keyboard_shortcut(),
        "focused": focused,
    })
}
