//! What `case.json` says of a frame, as conformance/README.md lays it out: the accessibility tree a screen reader gets,
//! and the lines of text painted. The gallery reads a story's by it, and the app's test driver a whole window's.
//!
//! The tree is GPUI's own, read from `Window::debug_a11y_tree_json` with a screen reader simulated: its roles, names,
//! descriptions, values, levels, toggled, expanded and selected, its numeric values, its order and its focus. That
//! JSON doesn't print a node's box, nor the states a part of its own may write that GPUI's divs can't (disabled,
//! read-only, required, invalid, busy, modal, live, has-popup, current); those come from the kit's record of the same
//! node (`althar_kit::observe`), found by its AccessKit id. A node in the tree the kit didn't record has no box, and
//! the capture fails rather than guess one.
//!
//! The lines of text are GPUI's record of what it painted (`Window::take_painted_text`), whatever drew them.

use std::collections::HashMap;

use althar_kit::observe;
use anyhow::{Context as _, Result, bail};
use gpui_kit::{
    Bounds, Hsla, PaintedText, Pixels, Rgba, accesskit, point, px, rounded_heights, size,
};
use serde::Serialize;
use serde_json::Value;

pub mod roles;

#[derive(Serialize)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Serialize, Clone, Copy)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// To 0.01 of a CSS pixel, as the README rounds every box.
fn round(value: f32) -> f64 {
    (value as f64 * 100.).round() / 100.
}

impl Rect {
    /// `bounds`, from `origin`'s top-left corner.
    pub fn of(bounds: Bounds<Pixels>, origin: Bounds<Pixels>) -> Rect {
        Rect {
            x: round(f32::from(bounds.left() - origin.left())),
            y: round(f32::from(bounds.top() - origin.top())),
            width: round(f32::from(bounds.size.width)),
            height: round(f32::from(bounds.size.height)),
        }
    }

    /// `bounds` in the viewport.
    pub fn absolute(bounds: Bounds<Pixels>) -> Rect {
        Rect::of(bounds, Bounds::default())
    }
}

#[derive(Serialize)]
pub struct Node {
    /// Its node's id in the window's AccessKit tree, by which the motion capture finds it in each frame.
    #[serde(skip)]
    pub id: u64,
    pub role: &'static str,
    pub name: String,
    pub description: String,
    pub value: Option<String>,
    pub level: Option<u64>,
    pub states: Vec<&'static str>,
    pub props: serde_json::Map<String, Value>,
    #[serde(rename = "box")]
    pub bounds: Rect,
    pub depth: usize,
    pub layer: usize,
}

#[derive(Serialize)]
pub struct Text {
    pub text: String,
    #[serde(rename = "box")]
    pub bounds: Rect,
    pub color: String,
}

/// Whitespace collapsed, as an accessible name is.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The meaningful nodes of the tree, in its order, each with its box from the kit's record: one with none is an error.
pub fn nodes(tree: &str, recorded: &[observe::Node], root: Bounds<Pixels>) -> Result<Vec<Node>> {
    nodes_with(tree, recorded, root, |role, name| {
        bail!(
            "the tree's {role} node \"{name}\" has no box: the kit didn't record it (call .observe() on it)"
        )
    })
}

/// [`nodes`], where `unplaced` says whether one the kit has no box of is left out: what a window clips away whole isn't
/// painted, and so not recorded.
pub fn nodes_with(
    tree: &str,
    recorded: &[observe::Node],
    root: Bounds<Pixels>,
    unplaced: impl Fn(&str, &str) -> Result<()>,
) -> Result<Vec<Node>> {
    let tree: Value = serde_json::from_str(tree).context("the accessibility tree is JSON")?;
    let all = tree["nodes"].as_object().context("the tree has nodes")?;
    let top = tree["root"].as_str().context("the tree has a root")?;
    let focus = tree["gpui_focus"].as_str();
    // A role that is a live region by itself (`role="status"`) says so here by both, and there by no `aria-live`, which is
    // what Radix looks for.
    let implied = |role| matches!(role, accesskit::Role::Status | accesskit::Role::Alert);
    // What is under a modal dialog is hidden from the tree, as the web's `aria-hidden` hides it: but a live region there
    // and what holds it, which Radix leaves (its `hideOthers`).
    let modal = observe::modal_layer(recorded);
    let live: Vec<&observe::Node> = match modal {
        Some(_) => (recorded.iter())
            .filter(|node| node.node.live().is_some() && !implied(node.node.role()))
            .collect(),
        None => Vec::new(),
    };
    // The region a button says its result in stands beside it on the web, and in it here (the kit's `ActionButton::says`):
    // what holds the button holds the region, and the button doesn't.
    let holds_live = |node: &observe::Node| {
        node.node.role() != accesskit::Role::Button
            && (live.iter()).any(|live| live.path.starts_with(&node.path))
    };
    let recorded: HashMap<u64, &observe::Node> =
        recorded.iter().map(|node| (node.id, node)).collect();

    let mut kept = Vec::new();
    // Depth first, as a screen reader reads it: (the node's key, how many kept nodes hold it).
    let mut stack = vec![(top.to_owned(), 0usize)];
    while let Some((key, depth)) = stack.pop() {
        let node = &all[&key];
        let aria = &node["aria"];
        let role = aria["role"].as_str().unwrap_or_default();
        let name = collapse(aria["label"].as_str().unwrap_or_default());
        let mut holds = depth;
        // A menu's line between its groups is said to assistive technology by the window alone, with no part of the kit's
        // to be found by: kept only where it can be focused, as here it can't.
        let line = role == "Splitter" && name.is_empty();
        if let Some(aria_role) = roles::aria(role) {
            let id: u64 = node["accesskit_id"]
                .as_str()
                .context("a node has an id")?
                .parse()?;
            if line && !recorded.contains_key(&id) {
                continue;
            }
            let record = recorded.get(&id);
            if record.is_none() {
                unplaced(role, &name)?;
            }
            let shown = |record: &observe::Node| {
                let focusable = record.node.supports_action(accesskit::Action::Focus);
                let hidden = modal.is_some_and(|modal| record.layer < modal) && !holds_live(record);
                !hidden && roles::kept(aria_role, !name.is_empty(), focusable)
            };
            if let Some(record) = record.filter(|record| shown(record)) {
                kept.push(node_of(
                    aria_role,
                    role,
                    name,
                    aria,
                    &record.node,
                    focus == Some(key.as_str()) || (focus.is_none() && record.focused),
                    record,
                    root,
                    depth,
                ));
                holds += 1;
            }
        } else if role.is_empty() {
            bail!("a node in the tree has no role: {node}");
        }
        if let Some(children) = node["children"].as_array() {
            for child in children.iter().rev() {
                stack.push((
                    child.as_str().context("a child is a key")?.to_owned(),
                    holds,
                ));
            }
        }
    }
    Ok(kept)
}

#[allow(clippy::too_many_arguments)]
fn node_of(
    aria_role: &'static str,
    role: &str,
    name: String,
    aria: &Value,
    record: &accesskit::Node,
    focused: bool,
    recorded: &observe::Node,
    root: Bounds<Pixels>,
    depth: usize,
) -> Node {
    let mut states = Vec::new();
    match aria["toggled"].as_str() {
        // AccessKit has no toggle button: a button toggled is `aria-pressed`, as a browser says it.
        Some("True") if role == "ToggleButton" || role == "Button" => states.push("pressed"),
        Some("True") => states.push("checked"),
        Some("Mixed") => states.push("mixed"),
        _ => {}
    }
    match aria["expanded"].as_bool() {
        Some(true) => states.push("expanded"),
        Some(false) => states.push("collapsed"),
        None => {}
    }
    if aria["selected"].as_bool() == Some(true) {
        states.push("selected");
    }
    if focused {
        states.push("focused");
    }
    if role == "MultilineTextInput" {
        states.push("multiline");
    }
    // What the tree's JSON leaves out, from the same node as the kit recorded it.
    for (state, set) in [
        ("disabled", record.is_disabled()),
        ("readonly", record.is_read_only()),
        ("required", record.is_required()),
        ("invalid", record.invalid().is_some()),
        ("busy", record.is_busy()),
        ("modal", record.is_modal()),
    ] {
        if set {
            states.push(state);
        }
    }
    states.sort_unstable();

    let mut props = serde_json::Map::new();
    for (prop, field) in [
        ("valuenow", "numeric_value"),
        ("valuemin", "min_numeric_value"),
        ("valuemax", "max_numeric_value"),
    ] {
        if let Some(number) = aria[field].as_f64() {
            props.insert(prop.into(), number.into());
        }
    }
    if let Some(current) = record.aria_current() {
        props.insert(
            "current".into(),
            format!("{current:?}").to_lowercase().into(),
        );
    }
    if let Some(popup) = record.has_popup() {
        props.insert(
            "haspopup".into(),
            format!("{popup:?}").to_lowercase().into(),
        );
    }
    match record.live() {
        Some(accesskit::Live::Polite) => _ = props.insert("live".into(), "polite".into()),
        Some(accesskit::Live::Assertive) => _ = props.insert("live".into(), "assertive".into()),
        _ => {}
    }

    // A field of several lines keeps its lines, as Chromium gives its value.
    let value = aria["value"]
        .as_str()
        .map(|value| match role.ends_with("Input") {
            // A field's value is what was typed, spaces and all, as Chromium gives it.
            true => value.to_owned(),
            false => collapse(value),
        })
        .or_else(|| {
            aria["numeric_value"]
                .as_f64()
                .map(|number| number.to_string())
        });
    Node {
        id: recorded.id,
        role: aria_role,
        name,
        description: collapse(aria["description"].as_str().unwrap_or_default()),
        value,
        level: aria["level"].as_u64(),
        states,
        props,
        bounds: Rect::of(recorded.bounds, root),
        depth,
        // The overlay it is in, as the kit's overlays record theirs (`observe::in_layer`).
        layer: recorded.layer,
    }
}

/// A line of text as a browser gives its box, and whether it shows.
pub struct Line {
    text: String,
    /// From its first glyph to the end of its last character, and from its font's ascent above the baseline to its
    /// descent below, each rounded to a pixel as Chromium rounds them, where it was drawn.
    bounds: Bounds<Pixels>,
    color: Hsla,
    /// Whether more than a sliver of it shows inside the window, its clip, and an opacity above nothing.
    visible: bool,
}

/// Clipped away, as the web's reader has it: what is left of a line is this or less across.
const GONE: Pixels = px(1.);

/// The lines GPUI painted, as `case.json` gives them, in a window at `scale`.
pub fn painted(lines: Vec<PaintedText>, viewport: Bounds<Pixels>, scale: f32) -> Vec<Line> {
    // A font's metrics are whole device pixels, as Chromium rounds them and the line was drawn by.
    let whole = |line: &PaintedText| {
        let (ascent, descent) = rounded_heights(line.ascent * scale, line.descent * scale);
        (ascent / scale, descent / scale)
    };
    lines
        .into_iter()
        .map(|line| {
            let (ascent, descent) = whole(&line);
            // From its ascent to its descent, across its line box: down from the box's top, or, for a line painted
            // turned (`writing-mode: vertical-rl`, a quarter clockwise), leftwards from the box's right, and so on
            // round.
            let (above, tall) = (line.baseline - ascent, ascent + descent);
            let (bounds, long) = (line.bounds, line.bounds.size);
            let glyphs = match line.turns % 4 {
                0 => Bounds::new(
                    point(bounds.left(), bounds.top() + above),
                    size(long.width, tall),
                ),
                1 => Bounds::new(
                    point(bounds.right() - above - tall, bounds.top()),
                    size(tall, long.height),
                ),
                2 => Bounds::new(
                    point(bounds.left(), bounds.bottom() - above - tall),
                    size(long.width, tall),
                ),
                _ => Bounds::new(
                    point(bounds.left() + above, bounds.top()),
                    size(tall, long.height),
                ),
            };
            // Its glyphs, not its line's room above and below them, as the web reads a line's own box.
            let drawn = line.paint_scale.map_bounds(glyphs);
            let shows = drawn.intersect(&line.content_mask).intersect(&viewport);
            Line {
                text: line.text.to_string(),
                bounds: drawn,
                color: line.color,
                visible: shows.size.width > GONE && shows.size.height > GONE && line.opacity > 0.,
            }
        })
        .collect()
}

/// The lines of text painted and shown, in reading order: top to bottom, then left to right.
pub fn texts(lines: &[Line], root: Bounds<Pixels>) -> Vec<Text> {
    let mut texts: Vec<Text> = lines
        .iter()
        .filter(|line| line.visible && line.color.a > 0.)
        .map(|line| Text {
            text: collapse(&line.text),
            bounds: Rect::of(line.bounds, root),
            color: hex(line.color),
        })
        .collect();
    texts.sort_by(|a, b| {
        (a.bounds.y, a.bounds.x)
            .partial_cmp(&(b.bounds.y, b.bounds.x))
            .unwrap()
    });
    texts
}

/// `#rrggbb`, with `aa` where it isn't opaque.
fn hex(colour: Hsla) -> String {
    let Rgba { r, g, b, a } = Rgba::from(colour);
    let byte = |channel: f32| (channel.clamp(0., 1.) * 255.).round() as u8;
    if byte(a) == 255 {
        format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
    } else {
        format!(
            "#{:02x}{:02x}{:02x}{:02x}",
            byte(r),
            byte(g),
            byte(b),
            byte(a)
        )
    }
}
