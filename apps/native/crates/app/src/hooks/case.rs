//! `case`: the whole window as the conformance suite reads a story (conformance/README.md, "A case"): the accessibility
//! tree's meaningful nodes and the lines of text painted, each with its box, for `conformance/windows` to hold it to
//! Electron's page.

use althar_kit::observe;
use gpui_kit::{AnyWindowHandle, AsyncApp, Bounds};
use serde_json::{Value, json};

pub fn read(window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<Value, String> {
    let (tree, recorded, lines, viewport, facts) = cx
        .update(|cx| {
            window.update(cx, |_, window, cx| {
                window.keep_painted_text(true);
                observe::record(true);
                observe::begin_frame(window);
                // A frame drawn whole, with the tree a screen reader is given.
                window.read_accessibility_tree(cx);
                let viewport = Bounds::new(Default::default(), window.viewport_size());
                let read = (
                    window.debug_a11y_tree_json(),
                    observe::nodes(window),
                    althar_case::painted(
                        observe::page_text(window),
                        viewport,
                        window.scale_factor(),
                    ),
                    viewport,
                    super::window_facts(window, cx),
                );
                observe::begin_frame(window);
                observe::record(false);
                window.keep_painted_text(false);
                read
            })
        })
        .map_err(|_| "the window has closed".to_owned())?;
    let tree = tree.ok_or("no accessibility tree was given")?;
    // A heading for a screen reader alone, in a box of no size, is clipped away whole and not painted: said apart.
    let unplaced = std::cell::RefCell::new(Vec::new());
    let nodes = althar_case::nodes_with(&tree, &recorded, viewport, |role, name| {
        unplaced.borrow_mut().push(format!("{role} \"{name}\""));
        Ok(())
    })
    .map_err(|error| format!("{error:#}"))?;
    Ok(json!({
        "theme": facts["appearance"],
        "scale": facts["scale"],
        "viewport": { "width": facts["width"], "height": facts["height"] },
        "nodes": nodes,
        "unplaced": unplaced.into_inner(),
        "texts": althar_case::texts(&lines, viewport),
    }))
}
