//! What a story does over time, written as `motion.json` (`conformance/README.md`, "`motion.json`"): the story drawn
//! again in the test app on a clock the capture steps, from its first frame through its play to where it settles,
//! and sampled at the web's times. Each sample reads what the kit recorded of the frame (`althar_kit::observe`): the
//! box each part with a role was drawn in, moved and scaled, and the opacity it was painted at, and the same of each
//! part named for it (`ObservePart::part`). What moved is what changed between samples: a node of the case by its
//! index, a named part by its name.
//!
//! A play runs on the same clock through its driver, in a host that splits the driver's ticks at each sample, so the
//! frames sampled are drawn at the sample's time whatever the play does between them.

use std::{collections::HashMap, rc::Rc, time::Duration};

use althar_kit::Appearance;
use anyhow::Result;
use gpui_kit::{AppContext as _, Bounds, Hsla, Pixels, PlatformInput, Size, TestAppContext};
use serde_json::{Value, json};

use althar_kit::observe::{self, Looped};

use crate::{
    capture::open_in_tree,
    case,
    data::Story,
    plays::{self, Host, Op, Published, Tree},
    tree::Drawing,
};

/// When to sample, in ms after the trigger (`conformance/web/motion.ts`'s plan): these, then every half second until
/// nothing moves, for five seconds at most; and a frame every 1/60 s between.
const TIMES: [u64; 13] = [0, 16, 33, 50, 75, 100, 150, 200, 300, 400, 500, 700, 1000];
const EVERY: u64 = 500;
const CAP: u64 = 5000;
const FRAME_NS: u64 = 1_000_000_000 / 60;

/// What a sample reads of one thing: where it was drawn and how opaque.
#[derive(Clone, Copy, PartialEq)]
struct Row {
    bounds: Bounds<Pixels>,
    opacity: f32,
    /// Where it loops for ever, where it is in its round: the capture doesn't wait for it to settle. `bounds` is its
    /// box before it is turned or scaled.
    looped: Option<Looped>,
    /// Its background and its words' colour, where the kit's CSS engine painted it.
    colours: Option<(Option<Hsla>, Option<Hsla>)>,
    /// The part a node goes by where it is gone by the end, as the web names it (`observe::Said::part`).
    alias: Option<&'static str>,
    /// Its box as laid out, before any scale it was painted at.
    laid: Bounds<Pixels>,
}

/// A thing sampled: a node of the case, by its id in the tree, or a part, by its name (`indicator#2` for the second).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Key {
    Node(u64),
    Part(String),
}

struct Recorder {
    /// The clock, from the trigger.
    now: Duration,
    /// Each sample's time, in ms, and what it read.
    samples: Vec<(u64, HashMap<Key, Row>)>,
    /// The order things were first drawn in.
    seen: Vec<Key>,
    /// The play's presses, releases and keys, and when.
    interactions: Vec<Value>,
    /// Whether the last frame drawn asked for another.
    asked: usize,
    /// Each node's nearest recorded ancestor, as last drawn.
    parents: HashMap<Key, Key>,
}

impl Recorder {
    fn next_sample(&self) -> u64 {
        let taken = self.samples.len();
        match TIMES.get(taken) {
            Some(&t) => t,
            None => TIMES[TIMES.len() - 1] + EVERY * (taken + 1 - TIMES.len()) as u64,
        }
    }

    fn until_sample(&self) -> Duration {
        Duration::from_millis(self.next_sample()).saturating_sub(self.now)
    }

    /// Draws a frame and reads it as the next sample.
    fn sample(&mut self, tree: &mut Tree) -> Result<()> {
        let at = self.next_sample();
        self.asked = tree.apply(&Op::Frame)?.asked;
        let published = tree.published();
        let drawn = read(published);
        // In the order they were drawn, so the items are listed in it.
        for (key, _) in &drawn {
            if !self.seen.contains(key) {
                self.seen.push(key.clone());
            }
        }
        let read: HashMap<Key, Row> = drawn.into_iter().collect();
        // What each thing was drawn in: the nearest node or named part around it.
        let part_keys = part_keys(published);
        let key_of = |above: observe::Above| match above {
            observe::Above::Node(at) => published.nodes.get(at).map(|node| Key::Node(node.id)),
            observe::Above::Part(at) => part_keys.get(at).cloned(),
        };
        for node in &published.nodes {
            if let Some(parent) = node.above.and_then(key_of) {
                self.parents.insert(Key::Node(node.id), parent);
            }
        }
        for (part, key) in published.parts.iter().zip(&part_keys) {
            if let Some(parent) = part.above.and_then(key_of) {
                self.parents.insert(key.clone(), parent);
            }
        }
        self.samples.push((at, read));
        Ok(())
    }

    /// The clock moved on by `by`, with each sample due on the way taken at its time.
    fn advance(&mut self, by: Duration, tree: &mut Tree) -> Result<()> {
        let mut left = by;
        loop {
            let until = self.until_sample();
            if until > left {
                tree.apply(&Op::Tick(left))?;
                self.now += left;
                return Ok(());
            }
            tree.apply(&Op::Tick(until))?;
            self.now += until;
            left -= until;
            self.sample(tree)?;
        }
    }

    /// Whether the last two samples read the same, with nothing asking for a frame.
    fn still(&self) -> bool {
        match self.samples.as_slice() {
            // What loops for ever never settles, as on the web, which waits only for the rest: a turn that ends is
            // of the rest.
            [.., one, two] => {
                let settling = |read: &HashMap<Key, Row>| -> HashMap<Key, Row> {
                    read.iter()
                        .filter(|(_, row)| row.looped.is_none_or(|looped| looped.settles))
                        .map(|(key, row)| (key.clone(), *row))
                        .collect()
                };
                self.asked == 0 && settling(&one.1) == settling(&two.1)
            }
            _ => false,
        }
    }
}

/// Each named part's key: its name, numbered among those of the same name drawn before it (`indicator#2`).
fn part_keys(published: &Published) -> Vec<Key> {
    let mut named: HashMap<&str, usize> = HashMap::new();
    published
        .parts
        .iter()
        .map(|part| {
            let count = named.entry(part.name).or_default();
            *count += 1;
            Key::Part(match *count {
                1 => part.name.to_owned(),
                nth => format!("{}#{nth}", part.name),
            })
        })
        .collect()
}

/// What a frame drew of what can move: each node and named part drawn, with its box and opacity, in the window or
/// out of it, as the web's capture reads every element not `display: none`.
fn read(published: &Published) -> Vec<(Key, Row)> {
    let mut read = Vec::new();
    for node in &published.nodes {
        read.push((
            Key::Node(node.id),
            Row {
                bounds: node.bounds,
                opacity: node.opacity,
                looped: None,
                colours: node.said.as_ref().map(|said| (said.background, said.color)),
                alias: node.said.as_ref().and_then(|said| said.part),
                laid: node.laid,
            },
        ));
    }
    for (part, key) in published.parts.iter().zip(part_keys(published)) {
        read.push((
            key,
            Row {
                bounds: part.bounds,
                opacity: part.opacity,
                looped: part.looped,
                colours: part.colours,
                alias: None,
                laid: part.laid,
            },
        ));
    }
    read
}

/// The motion capture's host: the test app's window, with the clock's ticks split at each sample.
struct Sampled<'a, 'b> {
    tree: &'b mut Tree<'a>,
    recorder: &'b mut Recorder,
}

impl Host for Sampled<'_, '_> {
    fn apply(&mut self, op: &Op) -> Result<plays::Done> {
        let t = (self.recorder.now.as_secs_f64() * 1000.).round();
        match op {
            Op::Tick(by) => {
                self.recorder.advance(*by, self.tree)?;
                return Ok(plays::Done::default());
            }
            Op::Input(PlatformInput::MouseDown(_)) => self
                .recorder
                .interactions
                .push(json!({ "t": t, "kind": "press" })),
            Op::Input(PlatformInput::MouseUp(_)) => self
                .recorder
                .interactions
                .push(json!({ "t": t, "kind": "release" })),
            Op::Keystroke(keystroke) => self
                .recorder
                .interactions
                .push(json!({ "t": t, "kind": "key", "key": keystroke.key })),
            _ => {}
        }
        self.tree.apply(op)
    }

    fn published(&self) -> &Published {
        self.tree.published()
    }
}

/// The story's motion, as `motion.json` has it, where anything moved: from its first frame, through its play.
#[allow(clippy::too_many_arguments)]
pub fn capture(
    cx: &TestAppContext,
    drawing: Rc<Drawing>,
    story: &Story,
    shown: Appearance,
    viewport: Size<Pixels>,
    scale: f32,
    nodes: &[case::Node],
    root: Bounds<Pixels>,
) -> Result<Option<Value>> {
    // Loops run while it samples, as the web's run, without asking for frames: it draws one every 1/60 s itself. A
    // play presses as the web's motion capture presses, through user-event: no part shows the pointer.
    struct Sampling;
    impl Drop for Sampling {
        fn drop(&mut self) {
            althar_kit::foundations::loops::sample(false);
            althar_kit::foundations::loops::hold(true);
            althar_kit::control::unfelt_pointer(false);
        }
    }
    althar_kit::foundations::loops::hold(false);
    althar_kit::foundations::loops::sample(true);
    althar_kit::control::unfelt_pointer(true);
    let _sampling = Sampling;
    let (window, story_root) = open_in_tree(cx, drawing.clone(), story, shown, viewport, scale)?;
    let mut recorder = Recorder {
        now: Duration::ZERO,
        samples: Vec::new(),
        seen: Vec::new(),
        interactions: Vec::new(),
        asked: 0,
        parents: HashMap::new(),
    };
    // The trigger: the story's first frame.
    let mut tree = Tree::new(cx, window);
    recorder.sample(&mut tree)?;
    let played = plays::has_play(story)?;
    if played {
        // The web runs a play's steps at the trigger's time, and what they change is styled at its next frame:
        // what they set going starts a frame on. Natively a change is drawn as it is made, so the play starts a
        // frame on, at the next sample's time, and what it sets going starts where the web's does.
        let first_frame = Duration::from_millis(TIMES[1]);
        tree.apply(&Op::Tick(first_frame))?;
        recorder.now += first_frame;
        // The tree stays the play's, with what it last published: a new one has published nothing, and a story
        // that settles during its play, with all the samples taken, would then have no nodes to write.
        let host = Sampled {
            tree: &mut tree,
            recorder: &mut recorder,
        };
        plays::play_in(story, &drawing, story_root, host, viewport)?;
    }
    // Then a frame every 1/60 s, and the samples due, until nothing moves.
    let mut frames = recorder.now.as_nanos() as u64 / FRAME_NS;
    let settled = loop {
        if recorder.samples.len() >= TIMES.len() && recorder.still() {
            break true;
        }
        if recorder.next_sample() > CAP {
            break false;
        }
        let frame = Duration::from_nanos((frames + 1) * FRAME_NS).saturating_sub(recorder.now);
        let until = recorder.until_sample();
        if until < frame {
            // The sample draws its own frame, at its time; the frame due after it is still to come.
            recorder.advance(until, &mut tree)?;
            // A sample well before the frame due draws a frame of its own, and the one due is still drawn.
            if frame - until >= Duration::from_millis(1) {
                frames -= 1;
            }
        } else {
            // A sample due as the frame is, takes that frame: it isn't drawn twice.
            let sampled = recorder.samples.len();
            recorder.advance(frame, &mut tree)?;
            if recorder.samples.len() == sampled {
                tree.apply(&Op::Frame)?;
            }
            frames += 1;
        }
    };
    // The ids of the nodes in this window: the tree where the story settled, read as the case's was, node for node.
    let last = tree.published();
    let here = match &last.tree {
        Some(a11y) => case::nodes(a11y, &last.nodes, root)?,
        None => Vec::new(),
    };
    let same = here.len() == nodes.len()
        && here
            .iter()
            .zip(nodes)
            .all(|(one, two)| one.role == two.role && one.name == two.name);
    cx.clone()
        .update_window(window, |_, window, _| window.remove_window())?;
    cx.run_until_parked();
    Ok(file(&recorder, played, settled, &here, !same, root))
}

/// The samples as `motion.json`: each thing that moved, and its values at each sample where it was drawn, against
/// where it settles (where it was last drawn).
fn file(
    recorder: &Recorder,
    played: bool,
    settled: bool,
    nodes: &[case::Node],
    tree_differs: bool,
    root: Bounds<Pixels>,
) -> Option<Value> {
    let index: HashMap<u64, usize> = nodes
        .iter()
        .enumerate()
        .map(|(at, node)| (node.id, at))
        .collect();
    // The part a node goes by, from any sample that drew it.
    let alias = |key: &Key| {
        recorder
            .samples
            .iter()
            .find_map(|(_, read)| read.get(key).and_then(|row| row.alias))
    };
    // The web numbers parts of one name among those that move (`handle::after`, `handle::after#2`), in the order
    // they were first drawn: a part that stays still takes no number.
    let mut renamed: HashMap<String, String> = HashMap::new();
    let mut counted: HashMap<String, usize> = HashMap::new();
    for key in &recorder.seen {
        if let Key::Part(name) = key
            && moves_itself(recorder, key)
        {
            let base = name.split('#').next().unwrap_or(name).to_owned();
            let count = counted.entry(base.clone()).or_default();
            *count += 1;
            let numbered = match *count {
                1 => base,
                nth => format!("{base}#{nth}"),
            };
            renamed.insert(name.clone(), numbered);
        }
    }
    let mut items = Vec::new();
    let mut moving = Vec::new();
    for key in &recorder.seen {
        let drawn: Vec<&Row> = recorder
            .samples
            .iter()
            .filter_map(|(_, read)| read.get(key))
            .collect();
        if !moves_itself(recorder, key) {
            continue;
        }
        let stays = recorder
            .samples
            .last()
            .is_some_and(|(_, read)| read.contains_key(key));
        let item = match key {
            Key::Node(id) => match (index.get(id), alias(key)) {
                (Some(&at), _) => {
                    json!({ "index": at, "role": nodes[at].role, "name": nodes[at].name })
                }
                // A node gone by the end isn't one of the case's: the web names it as a part, by its class, where
                // the kit says it (an overlay's panel).
                (None, Some(name)) => json!({ "part": name, "what": name, "gone": true }),
                (None, None) => continue,
            },
            Key::Part(name) => {
                let name = &renamed[name];
                let mut item = json!({ "part": name, "what": name });
                if !stays {
                    item["gone"] = json!(true);
                }
                item
            }
        };
        items.push(item);
        // Where it rests: as last drawn, or, gone by the end, its box as laid out, which the web reads a gone
        // element's own transform against.
        let mut rest = **drawn.last()?;
        if !stays {
            rest.bounds = rest.laid;
        }
        moving.push((key, rest));
    }
    if items.is_empty() {
        return None;
    }
    let keyed = |key: &Key| match key {
        Key::Node(id) => match index.get(id) {
            Some(at) => json!({ "index": at }),
            None => json!({ "part": alias(key) }),
        },
        Key::Part(name) => json!({ "part": renamed[name] }),
    };
    let samples: Vec<Value> = recorder
        .samples
        .iter()
        .map(|(t, read)| {
            let drawn: Vec<Value> = moving
                .iter()
                .filter_map(|(key, rest)| {
                    let row = read.get(key)?;
                    let mut entry = keyed(key);
                    let (here, there) = (centre(row.bounds), centre(rest.bounds));
                    let scale = if f32::from(rest.bounds.size.width) > 0. {
                        row.bounds.size.width / rest.bounds.size.width
                    } else if f32::from(rest.bounds.size.height) > 0. {
                        row.bounds.size.height / rest.bounds.size.height
                    } else {
                        1.
                    };
                    let looped = row.looped.unwrap_or_default();
                    // A loop's own scale and opacity are its keyframes', as the web reads a transform's own.
                    let (scale, opacity) = (
                        looped.scale.unwrap_or(scale),
                        row.opacity * looped.opacity.unwrap_or(1.),
                    );
                    // A pseudo-element has no box on the web, which reads only its own transform: how far its
                    // keyframes have moved it since its round began. Here, where it is in what holds it, against
                    // where it first was there, whatever moves and scales what holds it meanwhile.
                    let (dx, dy) = match looped.pseudo {
                        true => {
                            let within = |row: &Row, read: &HashMap<Key, Row>| {
                                let at = centre(row.bounds);
                                match recorder
                                    .parents
                                    .get(key)
                                    .and_then(|parent| read.get(parent))
                                {
                                    Some(parent) if f32::from(parent.laid.size.width) > 0. => {
                                        let scale =
                                            parent.bounds.size.width / parent.laid.size.width;
                                        (
                                            (at.0 - f32::from(parent.bounds.origin.x)) / scale,
                                            (at.1 - f32::from(parent.bounds.origin.y)) / scale,
                                        )
                                    }
                                    _ => at,
                                }
                            };
                            let now = within(row, read);
                            let first = recorder
                                .samples
                                .iter()
                                .find_map(|(_, read)| read.get(key).map(|row| within(row, read)))
                                .unwrap_or(now);
                            (now.0 - first.0, now.1 - first.1)
                        }
                        false => (here.0 - there.0, here.1 - there.1),
                    };
                    entry["opacity"] = json!(round(opacity, 1000.));
                    entry["dx"] = json!(round(dx, 100.));
                    entry["dy"] = json!(round(dy, 100.));
                    entry["scale"] = json!(round(scale, 10000.));
                    if let Some((background, color)) = row.colours {
                        entry["background"] = json!(hex(background));
                        if let Some(color) = color {
                            entry["color"] = json!(hex(Some(color)));
                        }
                    }
                    if let Some(degrees) = looped.rotate {
                        entry["rotate"] = json!(round(degrees, 100.));
                    }
                    // A pseudo-element has no box the web can read; a part turned is boxed as a browser boxes it,
                    // round its turned corners, and one scaled, scaled.
                    if !looped.pseudo {
                        let drawn = turned(row.bounds, looped.rotate.unwrap_or(0.));
                        let drawn = match looped.scale {
                            Some(scale) => Bounds::centered_at(
                                drawn.center(),
                                gpui_kit::size(drawn.size.width * scale, drawn.size.height * scale),
                            ),
                            None => drawn,
                        };
                        entry["box"] = json!({
                            "x": round(f32::from(drawn.origin.x - root.origin.x), 100.),
                            "y": round(f32::from(drawn.origin.y - root.origin.y), 100.),
                            "width": round(f32::from(drawn.size.width), 100.),
                            "height": round(f32::from(drawn.size.height), 100.),
                        });
                    }
                    Some(entry)
                })
                .collect();
            json!({ "t": t, "nodes": drawn })
        })
        .collect();
    let mut motion = json!({
        "trigger": if played { "play" } else { "mount" },
        "frame": 16.667,
        "settled": settled,
        "items": items,
        "samples": samples,
    });
    if !recorder.interactions.is_empty() {
        motion["interactions"] = json!(recorder.interactions);
    }
    // Where the tree the motion ended on isn't the case's, an index may name another node, as on the web.
    if tree_differs {
        motion["treeDiffers"] = json!(true);
    }
    Some(motion)
}

/// Whether a thing moved by its own opacity or transform, not only with a node around it, as the web lists what moves:
/// its opacity against its parent's changed, or its box did, other than where its parent's move and scale took it.
fn moves_itself(recorder: &Recorder, key: &Key) -> bool {
    let pairs: Vec<(&Row, Option<&Row>)> = recorder
        .samples
        .iter()
        .filter_map(|(_, read)| {
            let row = read.get(key)?;
            let parent = recorder
                .parents
                .get(key)
                .and_then(|parent| read.get(parent));
            Some((row, parent))
        })
        .collect();
    // What holds it in a frame: the nearest of what it was last drawn in that the frame drew, as a list it is filed
    // under by the end may not have been there at the start.
    let holder = |read: &'_ HashMap<Key, Row>| {
        let mut above = recorder.parents.get(key);
        for _ in 0..64 {
            let at = above?;
            if let Some(row) = read.get(at) {
                return Some(*row);
            }
            above = recorder.parents.get(at);
        }
        None
    };
    let held: Vec<(&Row, Option<Row>)> = recorder
        .samples
        .iter()
        .filter_map(|(_, read)| Some((read.get(key)?, holder(read))))
        .collect();
    // A turn that ends moved where it turned: still, it only goes where what holds it goes.
    if pairs
        .iter()
        .any(|(row, _)| row.looped.is_some_and(|looped| looped.settles))
    {
        return pairs
            .windows(2)
            .any(|two| two[0].0.looped != two[1].0.looped);
    }
    // What loops for ever moves of itself, whatever holds it.
    if pairs.iter().any(|(row, _)| row.looped.is_some()) {
        return pairs.windows(2).any(|two| differ(two[0].0, two[1].0));
    }
    // Its own opacity, where its parent's shows it: unknown where the parent is transparent.
    let own: Vec<f32> = held
        .iter()
        .filter_map(|(row, parent)| match parent {
            Some(parent) if parent.opacity > 0.001 => Some(row.opacity / parent.opacity),
            Some(_) => None,
            None => Some(row.opacity),
        })
        .collect();
    if own.windows(2).any(|two| (two[0] - two[1]).abs() >= 0.002) {
        return true;
    }
    if !pairs.windows(2).any(|two| differ(two[0].0, two[1].0)) {
        return false;
    }
    // Its own colours, which nothing around it changes for it.
    let colours = |row: &Row| row.colours.map(|(b, c)| (hex(b), c.map(|c| hex(Some(c)))));
    if pairs
        .windows(2)
        .any(|two| colours(two[0].0) != colours(two[1].0))
    {
        return true;
    }
    // A box that jumps where the layout changes (a press opens what's under it) and stays: no transition or animation
    // of its own moves it, as one would through boxes between where it was and where it goes.
    let boxes: Vec<_> = pairs.iter().map(|(row, _)| row.bounds).collect();
    let between = boxes
        .windows(3)
        .any(|three| three[1] != three[0] && three[1] != three[2]);
    if !between {
        return false;
    }
    // Where its parent's transform puts it: its box where both settle, scaled and moved as its parent's was.
    let Some(&(rest, Some(parent_rest))) = pairs.last() else {
        return true;
    };
    let at = |row: &Row| {
        (
            f32::from(row.bounds.origin.x),
            f32::from(row.bounds.origin.y),
            f32::from(row.bounds.size.width),
            f32::from(row.bounds.size.height),
        )
    };
    // Laid out anew while its parent moves (a press opens what's under it as its panel enters), it is still only where
    // its parent's transform puts it: its box as laid out in each frame, scaled and moved as its parent's was drawn.
    let laid = |bounds: Bounds<Pixels>| {
        (
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        )
    };
    let carried = held.iter().all(|(row, parent)| {
        let Some(parent) = parent else { return false };
        let (x, y, w, h) = at(row);
        let (lx, ly, lw, lh) = laid(row.laid);
        let (qx, qy, qw, _) = at(parent);
        let (mx, my, mw, _) = laid(parent.laid);
        if mw <= 0. {
            return false;
        }
        let scale = qw / mw;
        (x - (qx + (lx - mx) * scale)).abs() <= 0.05
            && (y - (qy + (ly - my) * scale)).abs() <= 0.05
            && (w - lw * scale).abs() <= 0.05
            && (h - lh * scale).abs() <= 0.05
    });
    if carried {
        return false;
    }
    let (rx, ry, rw, rh) = at(rest);
    let (px, py, pw, _) = at(parent_rest);
    pairs.iter().any(|(row, parent)| {
        let Some(parent) = parent else { return true };
        let (x, y, w, h) = at(row);
        let (qx, qy, qw, _) = at(parent);
        let scale = if pw > 0. { qw / pw } else { 1. };
        let predicted = (
            qx + (rx - px) * scale,
            qy + (ry - py) * scale,
            rw * scale,
            rh * scale,
        );
        (x - predicted.0).abs() > 0.05
            || (y - predicted.1).abs() > 0.05
            || (w - predicted.2).abs() > 0.05
            || (h - predicted.3).abs() > 0.05
    })
}

/// Whether two samples of a thing differ by more than their rounding.
fn differ(one: &Row, two: &Row) -> bool {
    let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() < 0.005;
    (one.opacity - two.opacity).abs() >= 0.0005
        || !near(one.bounds.origin.x, two.bounds.origin.x)
        || !near(one.bounds.origin.y, two.bounds.origin.y)
        || !near(one.bounds.size.width, two.bounds.size.width)
        || !near(one.bounds.size.height, two.bounds.size.height)
        || one.looped != two.looped
        || one.colours.map(|(b, c)| (hex(b), c.map(|c| hex(Some(c)))))
            != two.colours.map(|(b, c)| (hex(b), c.map(|c| hex(Some(c)))))
}

/// A colour as the web's capture writes one: `#rrggbb`, or `#rrggbbaa` where it isn't opaque; none is transparent.
fn hex(colour: Option<Hsla>) -> String {
    let rgba = colour.map(|colour| colour.to_rgb()).unwrap_or_default();
    let byte = |value: f32| (value.clamp(0., 1.) * 255.).round() as u8;
    let a = byte(rgba.a);
    // Chromium keeps a colour that isn't opaque premultiplied, in bytes, and its computed style unpremultiplies it
    // again: at a faint alpha its channels come back coarse, and the web's capture reads them so.
    let channel = |value: f32| match a {
        255 => byte(value),
        0 => 0,
        _ => {
            let premultiplied = (f32::from(byte(value)) * f32::from(a) / 255.).round();
            (premultiplied * 255. / f32::from(a)).round().min(255.) as u8
        }
    };
    let (r, g, b) = (channel(rgba.r), channel(rgba.g), channel(rgba.b));
    match a {
        255 => format!("#{r:02x}{g:02x}{b:02x}"),
        _ => format!("#{r:02x}{g:02x}{b:02x}{a:02x}"),
    }
}

/// The box round `bounds` turned `degrees` about its centre.
fn turned(bounds: Bounds<Pixels>, degrees: f32) -> Bounds<Pixels> {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let size = gpui_kit::size(
        gpui_kit::px(width * cos.abs() + height * sin.abs()),
        gpui_kit::px(width * sin.abs() + height * cos.abs()),
    );
    Bounds::centered_at(bounds.center(), size)
}

fn centre(bounds: Bounds<Pixels>) -> (f32, f32) {
    let centre = bounds.center();
    (f32::from(centre.x), f32::from(centre.y))
}

fn round(value: f32, by: f32) -> f64 {
    ((value as f64) * by as f64).round() / by as f64
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use althar_kit::{Appearance, observe};
    use gpui_kit::{AppContext as _, Bounds, TestAppContext, TestDispatcher, px, size};

    use super::capture;
    use crate::{
        capture::open_in_tree, case, data::Data, frame::frame_width, plays, stories, tree::Frame,
    };

    /// A box the layout moves at once (a press opens what's above it) isn't moving of itself, as no transition of its
    /// own moves it; one that passes through boxes between is.
    #[test]
    fn a_box_that_jumps_moves_not_of_itself() {
        use std::collections::HashMap;

        use gpui_kit::point;

        use super::{Key, Recorder, Row, moves_itself};

        let row = |height: f32| Row {
            bounds: Bounds::new(point(px(0.), px(0.)), size(px(100.), px(height))),
            opacity: 1.,
            looped: None,
            colours: None,
            alias: None,
            laid: Bounds::default(),
        };
        let key = Key::Node(1);
        let recorded = |heights: &[f32]| Recorder {
            now: std::time::Duration::ZERO,
            samples: heights
                .iter()
                .enumerate()
                .map(|(at, height)| (at as u64 * 16, HashMap::from([(key.clone(), row(*height))])))
                .collect(),
            seen: vec![key.clone()],
            interactions: Vec::new(),
            asked: 0,
            parents: HashMap::new(),
        };
        assert!(!moves_itself(&recorded(&[100., 300., 300., 300.]), &key));
        assert!(moves_itself(&recorded(&[100., 200., 300., 300.]), &key));
    }

    /// A story whose play runs past the last of the first samples (1 s) and leaves it still has its nodes in
    /// `motion.json`: the samples after the play read the tree as the play left it, not one that has published
    /// nothing, which would write none of them and say the tree differs.
    #[test]
    fn a_play_that_ends_settled_after_a_second_still_writes_its_nodes() {
        let data = Data::new();
        let text_system = gpui_kit::platform::current_platform(true).text_system();
        let tree =
            TestAppContext::build_with_text_system(TestDispatcher::new(0), None, text_system);
        tree.update(althar_kit::init);
        tree.update(gpui_kit::base::init);
        let viewport = size(px(900.), px(900.));
        let story = stories::select(&data, &["primitives-branchselect--finding".into()])
            .unwrap()
            .remove(0);
        let frame = Frame {
            width: frame_width(story.layout, viewport.width),
            viewport,
        };
        let drawing = Rc::new(stories::drawing(&data, &story, frame, Appearance::Light).unwrap());

        // The case's nodes, where the play leaves the story.
        let (window, root) = open_in_tree(
            &tree,
            drawing.clone(),
            &story,
            Appearance::Light,
            viewport,
            1.,
        )
        .unwrap();
        plays::play(&story, &drawing, root.clone(), &tree, window, viewport).unwrap();
        let (a11y, recorded) = tree
            .clone()
            .update_window(window, |_, window, cx| {
                observe::begin_frame(window);
                window.refresh();
                window.draw(cx).clear(cx);
                (window.debug_a11y_tree_json(), observe::nodes(window))
            })
            .unwrap();
        tree.clone()
            .update_window(window, |_, window, _| window.remove_window())
            .unwrap();
        tree.run_until_parked();
        let root: Bounds<_> = root.get().unwrap_or_default();
        let nodes = case::nodes(&a11y.unwrap(), &recorded, root).unwrap();

        let motion = capture(
            &tree,
            drawing,
            &story,
            Appearance::Light,
            viewport,
            1.,
            &nodes,
            root,
        )
        .unwrap()
        .expect("the play moves something");
        tree.quit();

        assert_eq!(motion["settled"], true);
        // The play ran past the 13 samples the first second takes.
        assert!(motion["samples"].as_array().unwrap().len() >= 13);
        // What moved is the popover's panel, gone by the end, which the web names by its class.
        let items = motion["items"].as_array().unwrap();
        assert!(
            items
                .iter()
                .any(|item| item["part"] == "panel" && item["gone"] == true),
            "no panel among {items:?}"
        );
        assert!(motion.get("treeDiffers").is_none());
    }
}
