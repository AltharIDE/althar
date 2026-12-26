//! The kit's style system held to Chromium's: for a few stories of the web kit, every element as Chromium has it and
//! what it computes for it (`bun apps/native/scripts/cssGolden.ts` writes them to `tests/css/golden.json`). The same
//! elements are built here, each resolved from the compiled modules, and what the resolver gives is held to what
//! Chromium computed: the display, the box, the colours, the type, the shadows, the outline and the transform.

use std::{collections::BTreeMap, fs, path::Path, rc::Rc};

use althar_kit::css::{
    Css, Display, Len, Media, Paint, State, States, Vars,
    el::snapped,
    resolve::{self},
    sheet,
    tree::{GLOBAL, Node, Tree},
};
use althar_tokens as tokens;
use gpui_kit::{Hsla, Position, Rgba};
use serde::Deserialize;

#[derive(Deserialize)]
struct Golden {
    viewport: (f32, f32),
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    story: String,
    theme: String,
    nodes: Vec<Seen>,
}

#[derive(Deserialize)]
struct Seen {
    parent: i32,
    tag: String,
    /// Each class with its module's path, empty for a class of the page's.
    classes: Vec<(String, String)>,
    attrs: BTreeMap<String, String>,
    states: Vec<String>,
    text: bool,
    style: Vec<(String, String)>,
    computed: Computed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Computed {
    display: String,
    position: String,
    colour: [u8; 4],
    background: [u8; 4],
    font_size: Option<f32>,
    weight: f32,
    padding: [Option<f32>; 4],
    margin: [Option<f32>; 4],
    radius: [Option<f32>; 4],
    gap: [Option<f32>; 2],
    opacity: f32,
    shadows: Vec<Shadow>,
    outline: Option<f32>,
    outline_offset: Option<f32>,
    scale: f32,
    translate: [Option<f32>; 2],
}

#[derive(Deserialize)]
struct Shadow {
    colour: [u8; 4],
    x: f32,
    y: f32,
    blur: f32,
    spread: f32,
    inset: bool,
}

/// Whether a colour is the one Chromium painted, to a step of a byte once each is over its own alpha: a faint colour
/// read back from a canvas has lost what its alpha can't carry.
fn same_colour(ours: Hsla, theirs: [u8; 4]) -> bool {
    let ours = Rgba::from(ours);
    let alpha = f32::from(theirs[3]) / 255.;
    (ours.a - alpha).abs() <= 1.6 / 255.
        && [ours.r, ours.g, ours.b]
            .iter()
            .zip(&theirs[..3])
            .all(|(ours, theirs)| ((ours - f32::from(*theirs) / 255.) * alpha).abs() <= 1.6 / 255.)
}

fn state(name: &str) -> Option<State> {
    Some(match name {
        "hover" => State::Hover,
        "active" => State::Active,
        "focus" => State::Focus,
        "focus-visible" => State::FocusVisible,
        "focus-within" => State::FocusWithin,
        "disabled" => State::Disabled,
        "checked" => State::Checked,
        _ => return None,
    })
}

fn display(display: Display) -> &'static str {
    match display {
        Display::Block => "block",
        Display::Inline => "inline",
        Display::InlineBlock => "inline-block",
        Display::Flex => "flex",
        Display::InlineFlex => "inline-flex",
        Display::Grid => "grid",
        Display::InlineGrid => "inline-grid",
        Display::ListItem => "list-item",
        Display::WebkitBox => "flow-root",
        Display::Contents => "contents",
        Display::None => "none",
    }
}

/// `display` as an item of a flex or grid container computes it.
fn blockified(display: &str) -> &str {
    match display {
        "inline" | "inline-block" => "block",
        "inline-flex" => "flex",
        "inline-grid" => "grid",
        other => other,
    }
}

/// The properties the reader leaves unread because GPUI has nothing to draw them with.
const CANT_DRAW: &[&str] = &[
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
];

/// A string that lives as long as the modules do.
fn kept(text: &str) -> &'static str {
    Box::leak(text.to_owned().into_boxed_str())
}

#[test]
fn resolves_as_chromium_computes() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/css/golden.json");
    let golden: Golden = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let mut wrong: Vec<String> = Vec::new();
    let mut held = 0;
    for case in &golden.cases {
        let media = Media::desktop(
            match &*case.theme {
                "dark" => tokens::Theme::dark(),
                _ => tokens::Theme::light(),
            },
            golden.viewport,
        );
        let mut tree = Tree::default();
        // Each element's node, its style, and whether every class it has is a kit module's: whether its style here
        // is all of its style there.
        let mut made: Vec<(u32, Rc<Css>, bool)> = Vec::with_capacity(case.nodes.len());
        for seen in &case.nodes {
            let mut known = true;
            let mut node = match seen.parent {
                // The story's root is the root every part stands under.
                -1 => resolve::root(),
                _ => Node::new(seen.tag.clone()),
            };
            for (module, class) in &seen.classes {
                match (&**module, sheet::sheet(module)) {
                    ("", _) if seen.parent == -1 => {}
                    ("", _) => node.classes.push((GLOBAL, kept(class))),
                    (_, Some(sheet)) => node.class(sheet, kept(class)),
                    // A story's own module, which the kit doesn't compile.
                    (_, None) => known = false,
                }
            }
            for (name, value) in &seen.attrs {
                node.attrs.push((name.clone().into(), value.clone().into()));
            }
            node.states = seen
                .states
                .iter()
                .filter_map(|name| state(name))
                .fold(States::default(), |states, state| states.with(state, true));
            node.has_text = seen.text;
            for (name, value) in &seen.style {
                node.inline
                    .push((name.clone().into(), value.clone().into()));
            }
            let parent = usize::try_from(seen.parent)
                .ok()
                .map(|parent| made[parent].0);
            let above = parent.map_or_else(Vars::default, |parent| tree.node(parent).vars.clone());
            let id = tree.add(parent, node);
            let (css, vars) = resolve::resolve(&tree, id, None, &above, &media, false);
            tree.settle(id, &css, vars);
            made.push((id, css, known));
        }

        for (at, seen) in case.nodes.iter().enumerate() {
            let (_, css, known) = &made[at];
            // Held: an element of a kit module's, or one inside one (a button's `span`), none of whose classes are a
            // story's.
            let mut inside = false;
            let mut up = Some(at);
            while let Some(above) = up {
                inside |= case.nodes[above]
                    .classes
                    .iter()
                    .any(|(module, _)| !module.is_empty() && sheet::sheet(module).is_some());
                up = usize::try_from(case.nodes[above].parent).ok();
            }
            if !known || !inside {
                continue;
            }
            held += 1;
            let theirs = &seen.computed;
            let parent = usize::try_from(seen.parent).ok();
            let who = format!(
                "{} ({}) #{at} <{}> .{} {:?}",
                case.story,
                case.theme,
                seen.tag,
                seen.classes
                    .iter()
                    .map(|(_, class)| &**class)
                    .collect::<Vec<_>>()
                    .join("."),
                seen.states,
            );
            let mut differs = |what: &str, ours: String, theirs: String| {
                wrong.push(format!("{who}: {what}: {ours} here, {theirs} in Chromium"));
            };
            for unread in &css.unread {
                // A border of more than one colour is what GPUI can't draw: a spinner's arc, which the kit draws
                // itself.
                if !CANT_DRAW.iter().any(|name| unread.starts_with(name)) {
                    differs("unread", unread.clone(), "read".into());
                }
            }

            // Its type: its parent's computed size is its `em` for its own.
            let above = parent.and_then(|parent| case.nodes[parent].computed.font_size);
            if let (Some(above), Some(size)) = (above, theirs.font_size) {
                let ours = css.font_px(above);
                if (ours - size).abs() > 0.01 {
                    differs("font-size", ours.to_string(), size.to_string());
                }
            }
            let em = theirs.font_size.unwrap_or(13.);
            if let Some(weight) = css.weight
                && weight != theirs.weight
            {
                differs("font-weight", weight.to_string(), theirs.weight.to_string());
            }

            // What it declares, as Chromium computes it.
            if let Some(ours) = css.display {
                let in_flow = parent.is_some_and(|parent| {
                    matches!(
                        &*case.nodes[parent].computed.display,
                        "flex" | "inline-flex" | "grid" | "inline-grid"
                    )
                });
                let ours = match in_flow || css.position == Some(Position::Absolute) {
                    true => blockified(display(ours)),
                    false => display(ours),
                };
                if ours != theirs.display {
                    differs("display", ours.into(), theirs.display.clone());
                }
            }
            if let Some(ours) = css.position {
                let ours = match ours {
                    _ if css.extra.sticky == Some(true) => "sticky",
                    Position::Relative => "relative",
                    Position::Absolute => "absolute",
                };
                if ours != theirs.position && &*theirs.position != "fixed" {
                    differs("position", ours.into(), theirs.position.clone());
                }
            }
            let lengths = |ours: &[Option<Len>],
                           theirs: &[Option<f32>],
                           what: &str,
                           wrong: &mut Vec<String>| {
                for (side, (ours, theirs)) in ours.iter().zip(theirs).enumerate() {
                    // What it doesn't declare is the browser's: nothing, but for a tag's own margin.
                    let ours = match ours {
                        Some(ours) => ours.px(em),
                        None if what == "margin" => continue,
                        None => Some(0.),
                    };
                    if let (Some(ours), Some(theirs)) = (ours, theirs)
                        && (ours - theirs).abs() > 0.01
                    {
                        wrong.push(format!(
                            "{who}: {what} [{side}]: {ours} here, {theirs} in Chromium"
                        ));
                    }
                }
            };
            lengths(&css.padding, &theirs.padding, "padding", &mut wrong);
            lengths(&css.margin, &theirs.margin, "margin", &mut wrong);
            lengths(&css.radius, &theirs.radius, "border-radius", &mut wrong);
            if css.display.is_some_and(|display| {
                matches!(
                    display,
                    Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
                )
            }) {
                lengths(
                    &[css.row_gap, css.column_gap],
                    &theirs.gap,
                    "gap",
                    &mut wrong,
                );
            }
            let mut differs = |what: &str, ours: String, theirs: String| {
                wrong.push(format!("{who}: {what}: {ours} here, {theirs} in Chromium"));
            };
            match &css.background {
                Some(Paint::Colour(ours)) => {
                    if !same_colour(*ours, theirs.background) {
                        differs(
                            "background",
                            format!("{:?}", Rgba::from(*ours)),
                            format!("{:?}", theirs.background),
                        );
                    }
                }
                None if theirs.background[3] != 0 && seen.tag != "kbd" => {
                    differs(
                        "background",
                        "none".into(),
                        format!("{:?}", theirs.background),
                    );
                }
                None => {}
            }
            if let Some(ours) = css.colour
                && !same_colour(ours, theirs.colour)
            {
                differs(
                    "color",
                    format!("{:?}", Rgba::from(ours)),
                    format!("{:?}", theirs.colour),
                );
            }
            let opacity = css.opacity.unwrap_or(1.);
            if (opacity - theirs.opacity).abs() > 0.005 {
                differs("opacity", opacity.to_string(), theirs.opacity.to_string());
            }
            let ours = css.shadows.as_deref().unwrap_or_default();
            if ours.len() != theirs.shadows.len() {
                differs(
                    "box-shadow",
                    format!("{} shadows", ours.len()),
                    format!("{} shadows", theirs.shadows.len()),
                );
            } else {
                for (ours, theirs) in ours.iter().zip(&theirs.shadows) {
                    // GPUI's blur is the deviation: half of CSS's radius.
                    let numbers = [
                        (f32::from(ours.offset.x), theirs.x),
                        (f32::from(ours.offset.y), theirs.y),
                        (f32::from(ours.blur_radius) * 2., theirs.blur),
                        (f32::from(ours.spread_radius), theirs.spread),
                    ];
                    if ours.inset != theirs.inset
                        || numbers
                            .iter()
                            .any(|(ours, theirs)| (ours - theirs).abs() > 0.01)
                        || !same_colour(ours.color, theirs.colour)
                    {
                        differs(
                            "box-shadow",
                            format!("{numbers:?} {:?}", Rgba::from(ours.color)),
                            format!("{:?} inset {}", theirs.colour, theirs.inset),
                        );
                    }
                }
            }
            // As Chromium draws it on a screen of one pixel to the px.
            let outline = css.extra.outline.map_or(0., |(width, _)| match width {
                0. => 0.,
                width => snapped(width, 1.),
            });
            if let Some(theirs) = theirs.outline
                && (outline - theirs).abs() > 0.01
            {
                differs("outline", outline.to_string(), theirs.to_string());
            }
            if let (Some(ours), Some(theirs)) = (css.extra.outline_offset, theirs.outline_offset)
                && outline > 0.
                && (ours - theirs).abs() > 0.01
            {
                differs("outline-offset", ours.to_string(), theirs.to_string());
            }
            let scale = css.extra.transform.map_or(1., |transform| transform.scale)
                * css.scale.unwrap_or(1.);
            if (scale - theirs.scale).abs() > 0.001 {
                differs("transform", scale.to_string(), theirs.scale.to_string());
            }
            let moved = css
                .extra
                .translate
                .map_or((Some(0.), Some(0.)), |(x, y)| (x.px(em), y.px(em)));
            for (ours, theirs) in [moved.0, moved.1].iter().zip(&theirs.translate) {
                if let (Some(ours), Some(theirs)) = (ours, theirs)
                    && (ours - theirs).abs() > 0.01
                {
                    differs("translate", ours.to_string(), theirs.to_string());
                }
            }
        }
    }
    assert!(held > 200, "only {held} elements held to Chromium");
    assert!(
        wrong.is_empty(),
        "{} of what {held} elements resolve to differs from Chromium:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(60)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n"),
    );
}
