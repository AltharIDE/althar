//! What a story does over time, written as `motion.json` (`conformance/README.md`, "`motion.json`"): the story drawn
//! again in the test app on a clock the capture steps, from its first frame through its play to where it settles,
//! and sampled at the web's times. Each sample reads what the kit recorded of the frame (`althar_kit::observe`): the
//! box each part with a role was drawn in, moved and scaled, and the opacity it was painted at, and the same of each
//! part named for it (`ObservePart::part`). What moved is what changed between samples: a node of the case by its
//! index, a named part by its name.
//!
//! A play runs on the same clock through its driver, in a host that splits the driver's ticks at each sample, so the
//! frames sampled are drawn at the sample's time whatever the play does between them.

use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    time::{Duration, Instant},
};

use althar_kit::Appearance;
use anyhow::Result;
use gpui_kit::{
    AppContext as _, BackgroundExecutor, Bounds, DrawnAt, Hsla, Pixels, PlatformInput, Size,
    TestAppContext, point, px,
};
use serde_json::{Value, json};

use althar_kit::observe::{self, Looped, Moves};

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
/// When the frame `count` is drawn, at 1/60 s each: never short of it, so what lasts a whole number of frames (200 ms)
/// has ended at its last.
pub fn frame_time(count: u64) -> Duration {
    Duration::from_nanos((count * 1_000_000_000).div_ceil(60))
}

/// How many frames have been drawn by `now`.
fn frames_by(now: Duration) -> u64 {
    (now.as_nanos() as u64 * 60) / 1_000_000_000
}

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
    /// What moves it of itself, where the kit's CSS engine draws it.
    moves: Option<Moves>,
    /// Whether the engine named it, by its class, and not a component.
    styled: bool,
}

/// A thing's background and its words' colour, as `motion.json` writes them.
type Inks = Option<(String, Option<String>)>;

/// A thing sampled: a node of the case, by its id in the tree, or a part, by what it is from one frame to the next
/// ([`part_keys`]): its name may change as its classes do (a step's bar, `now i` then `done i`), and the web samples the
/// element.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Key {
    Node(u64),
    Part(u64),
}

/// The first frame drawn from `now` on, or, `after` it, once what was drawn at `now` has been: the display's, every
/// 1/60 s, and the one each sample draws.
fn frame_from(now: Duration, after: bool) -> Duration {
    // A frame a few nanoseconds from `now`, as a clock stepped by others' steps may be, is at it.
    let near = Duration::from_micros(10);
    let from = if after {
        now + near
    } else {
        now.saturating_sub(near)
    };
    let mut count = frames_by(from);
    if frame_time(count) < from {
        count += 1;
    }
    let frame = frame_time(count);
    let sample = (0..)
        .map(|taken| Duration::from_millis(sample_time(taken)))
        .find(|sample| *sample >= from)
        .unwrap_or(frame);
    frame.min(sample).max(now)
}

/// When the sample `taken` after the first is, in ms.
fn sample_time(taken: usize) -> u64 {
    match TIMES.get(taken) {
        Some(&t) => t,
        None => TIMES[TIMES.len() - 1] + EVERY * (taken + 1 - TIMES.len()) as u64,
    }
}

struct Recorder {
    /// The clock, from the trigger.
    now: Duration,
    /// The window's clock when the capture's was at the trigger.
    began: Instant,
    /// Each sample's time, in ms, and what it read.
    samples: Vec<(u64, HashMap<Key, Row>)>,
    /// What a frame drew once everything had settled, each loop held where its round starts, as the web has them: what a
    /// thing's moves are against.
    rest: HashMap<Key, Row>,
    /// The order things were first drawn in.
    seen: Vec<Key>,
    /// How far the window's clock is behind [`Self::now`].
    behind: Duration,
    /// The play's presses, releases and keys, and when.
    interactions: Vec<Value>,
    /// Whether the clock went on past the last sample, to end what still eased.
    ran_on: bool,
    /// Whether the clock stopped for good at a time (held.json).
    held: bool,
    /// Whether the last frame drawn asked for another.
    asked: usize,
    /// Whether what the window shows changed as time last passed.
    changed: bool,
    /// Each node's nearest recorded ancestor, as last drawn.
    parents: HashMap<Key, Key>,
    /// The name of each part kept by what it is, as last drawn.
    names: HashMap<Key, &'static str>,
    /// Each thing's box in the last frame drawn, and in how many frames it changed from the frame before.
    steps: HashMap<Key, (Bounds<Pixels>, usize)>,
    /// When each thing's box last changed, and whether it ever changed again a frame on: something moves it
    /// through the boxes between, where the layout puts a thing elsewhere at once.
    runs: HashMap<Key, (Duration, bool)>,
    /// Where each thing was last laid out against what it is drawn in (its nearest recorded ancestor's laid-out box)
    /// and how large, when that last changed, and whether it ever changed again a frame on: an animation of its
    /// own size or offsets, where a layout done anew changes it once (a popup's first frame, before it is placed).
    places: HashMap<Key, ([f32; 4], Option<Duration>, bool)>,
    /// Each thing's colours as last drawn, when they last changed, and whether they ever changed again a frame on:
    /// a transition eases them through the colours between, where a state that changes at once (a box ticked)
    /// paints the new ones in one frame.
    inks: HashMap<Key, (Inks, Option<Duration>, bool)>,
    /// What the last frame drew, and what was drawn before it that it didn't.
    here: HashSet<Key>,
    gone: HashSet<Key>,
    /// How many things went and came again.
    again: u64,
    /// The items drawn on as they leave their list ([`Recorder::left`]).
    leaving: HashSet<Key>,
    /// What the page said at the last sample ([`said`]), and whether it said something else at the one before.
    page: Option<u64>,
    altered: bool,
}

/// What the page says, whatever moves on it: its elements, with their classes and attributes, and its words. The web's
/// window stays open while any of it changes between two samples.
fn said(published: &Published) -> u64 {
    let mut hasher = DefaultHasher::new();
    crate::frame::forces().hash(&mut hasher);
    for one in &published.dom {
        (&one.tag, &one.classes, &one.attrs, &one.text).hash(&mut hasher);
    }
    for line in &published.lines {
        line.text.hash(&mut hasher);
    }
    hasher.finish()
}

impl Recorder {
    fn next_sample(&self) -> u64 {
        sample_time(self.samples.len())
    }

    /// How long until the next sample is due: none is once the window has ended, though a play goes on.
    fn until_sample(&self) -> Duration {
        match self.next_sample() {
            due if due > CAP => Duration::MAX,
            due => Duration::from_millis(due).saturating_sub(self.now),
        }
    }

    /// Draws a frame and reads it as the next sample.
    fn sample(&mut self, tree: &mut Tree) -> Result<()> {
        let at = self.next_sample();
        self.asked = tree.apply(&Op::Frame)?.asked;
        let published = tree.published();
        self.watch(published);
        let drawn = read(published);
        self.left(published, &drawn);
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
            if matches!(key, Key::Part(_)) {
                self.names.insert(key.clone(), part.name);
            }
        }
        // One of a list that has come to its place since: the web's list puts back what it set of its style as it ends.
        let away = |row: &Row| row.moves.is_some_and(|moves| moves.slides);
        let landed = self.samples.last().is_some_and(|(_, last)| {
            read.iter()
                .any(|(key, row)| last.get(key).is_some_and(away) && !away(row))
        });
        self.samples.push((at, read));
        let page = said(published);
        self.altered = self.page.replace(page) != Some(page) || landed;
        Ok(())
    }

    /// An item that left its list is drawn on by a part of its own; the web's is the item's own element, so what was
    /// sampled of the node it was is the part's.
    fn left(&mut self, published: &Published, drawn: &[(Key, Row)]) {
        let here: HashSet<&Key> = drawn.iter().map(|(key, _)| key).collect();
        let keys = part_keys(published);
        for (at, (part, key)) in published.parts.iter().zip(keys.iter().cloned()).enumerate() {
            if !part.left || self.seen.contains(&key) {
                continue;
            }
            let Some((_, last)) = self.samples.last() else {
                return;
            };
            let was = last.iter().find(|(node, row)| {
                // Its own node's, or one that went as another of its name came: only a node's row has an alias.
                !here.contains(node)
                    && row.alias == Some(part.name)
                    && stands_there(row.laid, part.laid)
            });
            let Some(was) = was.map(|(node, _)| node.clone()) else {
                continue;
            };
            // What it held is the same as well, each part by its name and its order there (a project's arc).
            let mut held: Vec<Key> = (self.seen.iter())
                .filter(|one| matches!(one, Key::Part(_)) && !here.contains(one))
                .filter(|one| last.contains_key(one) && self.within(one, &was))
                .cloned()
                .collect();
            let mut becomes = vec![(was, key)];
            for (part, key) in published.parts.iter().zip(&keys) {
                let same = |one: &Key| self.names.get(one) == Some(&part.name);
                if part.above == Some(observe::Above::Part(at))
                    && let Some(at) = held.iter().position(same)
                {
                    becomes.push((held.remove(at), key.clone()));
                }
            }
            for (was, key) in becomes {
                for (_, read) in &mut self.samples {
                    if let Some(row) = read.remove(&was) {
                        read.insert(key.clone(), row);
                    }
                }
                for seen in &mut self.seen {
                    if *seen == was {
                        *seen = key.clone();
                    }
                }
            }
        }
        for (part, key) in published.parts.iter().zip(part_keys(published)) {
            if part.left {
                self.leaving.insert(key);
            }
        }
    }

    /// Whether a part was last drawn somewhere in a node.
    fn within(&self, part: &Key, node: &Key) -> bool {
        std::iter::successors(self.parents.get(part), |above| self.parents.get(above))
            .take(64)
            .any(|above| above == node)
    }

    /// A node or a part that went and is drawn again (a menu closed and opened once more) is another, as the web's element made
    /// anew is: what was sampled of it before is the one's that went, by the part it stands for.
    fn come_again(&mut self, published: &Published) {
        let nodes = published.nodes.iter().map(|node| Key::Node(node.id));
        // In the order they are drawn, so what is numbered is numbered the same each time.
        let drawn: Vec<Key> = nodes.chain(part_keys(published)).collect();
        let now: HashSet<Key> = drawn.iter().cloned().collect();
        for was in drawn {
            if !self.gone.remove(&was) {
                continue;
            }
            let named = match &was {
                Key::Node(_) => (self.samples.iter())
                    .find_map(|(_, read)| read.get(&was).and_then(|row| row.alias)),
                Key::Part(_) => self.names.get(&was).copied(),
            };
            let Some(name) = named else {
                // Nothing the web would name: what holds it went with it, and says so.
                for (_, read) in &mut self.samples {
                    read.remove(&was);
                }
                continue;
            };
            self.again += 1;
            let mut hasher = DefaultHasher::new();
            ("again", self.again).hash(&mut hasher);
            let went = Key::Part(hasher.finish());
            for (_, read) in &mut self.samples {
                if let Some(row) = read.remove(&was) {
                    read.insert(went.clone(), row);
                }
            }
            for key in &mut self.seen {
                if *key == was {
                    *key = went.clone();
                }
            }
            for parent in self.parents.values_mut() {
                if *parent == was {
                    *parent = went.clone();
                }
            }
            if let Some(parent) = self.parents.get(&was).cloned() {
                self.parents.insert(went.clone(), parent);
            }
            fn hand_on<V>(all: &mut HashMap<Key, V>, was: &Key, went: &Key) {
                if let Some(value) = all.remove(was) {
                    all.insert(went.clone(), value);
                }
            }
            hand_on(&mut self.steps, &was, &went);
            hand_on(&mut self.runs, &was, &went);
            hand_on(&mut self.places, &was, &went);
            hand_on(&mut self.inks, &was, &went);
            self.names.insert(went, name);
        }
        let went: Vec<Key> = self.here.difference(&now).cloned().collect();
        self.gone.extend(went);
        self.here = now;
    }

    /// Notes each thing's box in a frame just drawn, a sample or one between two: a box that an animation moves
    /// changes frame after frame, and one laid out anew (its words changed, what is beside it grew) in one.
    fn watch(&mut self, published: &Published) {
        self.come_again(published);
        let drawn = read(published);
        let laid: HashMap<&Key, Bounds<Pixels>> =
            drawn.iter().map(|(key, row)| (key, row.laid)).collect();
        for (key, row) in &drawn {
            let within = (self.parents.get(key))
                .and_then(|parent| laid.get(parent))
                .map(|parent| parent.origin)
                .unwrap_or_default();
            let place = [
                f32::from(row.laid.origin.x - within.x),
                f32::from(row.laid.origin.y - within.y),
                f32::from(row.laid.size.width),
                f32::from(row.laid.size.height),
            ];
            let now = self.now;
            let ink: Inks = row
                .colours
                .map(|(background, color)| (hex(background), color.map(|color| hex(Some(color)))));
            match self.inks.get_mut(key) {
                Some((before, at, ran)) => {
                    if *before != ink {
                        let since = at.map(|at| now.saturating_sub(at));
                        if since.is_some_and(|since| {
                            !since.is_zero() && since <= Duration::from_millis(17)
                        }) {
                            *ran = true;
                        }
                        (*before, *at) = (ink, Some(now));
                    }
                }
                None => {
                    self.inks.insert(key.clone(), (ink, None, false));
                }
            }
            match self.places.get_mut(key) {
                Some((before, at, ran)) => {
                    let moved =
                        (before.iter().zip(place)).any(|(one, two)| (one - two).abs() >= 0.05);
                    if moved {
                        // A frame on from its last change: not its first, nor another of the same moment.
                        let since = at.map(|at| now.saturating_sub(at));
                        if since.is_some_and(|since| {
                            !since.is_zero() && since <= Duration::from_millis(17)
                        }) {
                            *ran = true;
                        }
                        (*before, *at) = (place, Some(now));
                    }
                }
                None => {
                    self.places.insert(key.clone(), (place, None, false));
                }
            }
        }
        for (key, row) in drawn {
            match self.steps.get_mut(&key) {
                Some((before, changed)) => {
                    if boxes_differ(*before, row.bounds) {
                        (*before, *changed) = (row.bounds, *changed + 1);
                        let now = self.now;
                        let run = self.runs.entry(key).or_insert((now, false));
                        // A frame on from its last change, not another change of the same moment (two steps of
                        // a play at one time).
                        let since = now.saturating_sub(run.0);
                        if !since.is_zero() && since <= Duration::from_millis(17) {
                            run.1 = true;
                        }
                        run.0 = now;
                    }
                }
                None => {
                    self.steps.insert(key, (row.bounds, 0));
                }
            }
        }
    }

    /// The clock moved on by `by`, with each sample due on the way taken at its time.
    fn advance(&mut self, by: Duration, tree: &mut Tree) -> Result<()> {
        let mut left = by;
        loop {
            let until = self.until_sample();
            // Nor any past the last there is, however long a play goes on.
            if until > left || self.next_sample() > CAP {
                self.tick(left, tree)?;
                self.now += left;
                return Ok(());
            }
            // A timer due just then rings once the sample is taken, as the web's clock draws a frame before it.
            let short = Duration::from_nanos(1).min(until);
            self.tick(until - short, tree)?;
            self.behind = short;
            self.now += until;
            left -= until;
            self.sample(tree)?;
        }
    }

    /// [`Self::advance`] to a frame, which the web's clock draws before a timer due at the same time rings.
    fn advance_to_frame(&mut self, by: Duration, tree: &mut Tree) -> Result<()> {
        // A sample due by then sees to it itself.
        if self.until_sample() <= by {
            return self.advance(by, tree);
        }
        let short = Duration::from_nanos(1).min(by);
        self.advance(by - short, tree)?;
        self.now += short;
        self.behind += short;
        Ok(())
    }

    /// The window's clock moved on. What a timer changes on the way shows from the first frame drawn after.
    fn tick(&mut self, by: Duration, tree: &mut Tree) -> Result<()> {
        // What rings just then, once the sample was drawn, shows at the frame after it.
        let sampled = (!self.behind.is_zero()).then_some(self.now);
        let by = by + std::mem::take(&mut self.behind);
        self.changed |= self
            .showing(Some(false), sampled, || tree.apply(&Op::Tick(by)))?
            .changed;
        Ok(())
    }

    /// Runs `draw`, a motion it starts told when it shows: at the first frame from then on, or, `Some(true)`, the first
    /// after; `None`, just then, as a frame that is due. None shows at a frame that was `drawn` already.
    fn showing<R>(
        &self,
        after: Option<bool>,
        drawn: Option<Duration>,
        draw: impl FnOnce() -> R,
    ) -> R {
        let began = self.began;
        BackgroundExecutor::draw_at(after.map(|after| -> DrawnAt {
            Rc::new(move |now| {
                let now = now.saturating_duration_since(began);
                let near = Duration::from_micros(10);
                let gone = drawn.is_some_and(|drawn| now <= drawn + near);
                began + frame_from(now, after || gone)
            })
        }));
        let drawn = draw();
        BackgroundExecutor::draw_at(None);
        drawn
    }

    /// Whether nothing asks for a frame, and the page is as it was at the sample before: it says the same, and the same
    /// things are drawn. What eased to its end between the two is still, as on the web, which waits for what runs and
    /// for what changes on the page; what loops for ever keeps nothing going, there or here.
    fn still(&self) -> bool {
        match self.samples.as_slice() {
            [.., (_, one), (_, two)] => {
                self.asked == 0
                    && !self.altered
                    && one.len() == two.len()
                    && one.keys().all(|key| two.contains_key(key))
            }
            _ => false,
        }
    }
}

/// Each named part's key: its name, numbered among those of the same name drawn before it (`indicator#2`); or, where
/// the kit says what it is from one frame to the next, that, under the node or part it was drawn in. What such a
/// part holds is kept with it, by its name there (its pseudo-element, which is that element's on the web).
fn part_keys(published: &Published) -> Vec<Key> {
    fn kept(above: Option<Key>, own: impl Hash) -> Key {
        let mut hasher = DefaultHasher::new();
        (above, own).hash(&mut hasher);
        Key::Part(hasher.finish())
    }
    /// A part's name, and its own id where it has one.
    type Named<'a> = (&'a str, Option<u64>);
    let mut within: HashMap<(Option<Key>, Named), usize> = HashMap::new();
    let mut placed: HashMap<(u64, &str), usize> = HashMap::new();
    let mut keys: Vec<Key> = Vec::with_capacity(published.parts.len());
    for part in &published.parts {
        // A part is recorded after what it was drawn in, so its parent's key is made already.
        let above = match part.above {
            Some(observe::Above::Node(at)) => {
                published.nodes.get(at).map(|node| Key::Node(node.id))
            }
            Some(observe::Above::Part(at)) => keys.get(at).cloned(),
            None => None,
        };
        let key = match (part.kept, above) {
            (Some(own), above) => kept(above, own),
            // Several of one name in one element are told apart by their order there: the first is it alone.
            (None, above @ Some(Key::Part(_))) => {
                // By its own id too, where it has one: another put in its place is another.
                let named = (part.name, part.own);
                let beside = within.entry((above.clone(), named)).or_default();
                *beside += 1;
                match *beside {
                    1 => kept(above, named),
                    nth => kept(above, (named, nth)),
                }
            }
            // One a component names is told from another of its name by the ids it is drawn under.
            (None, _) => {
                let nth = placed.entry((part.place, part.name)).or_default();
                *nth += 1;
                kept(None, (part.place, part.name, *nth))
            }
        };
        keys.push(key);
    }
    keys
}

/// What a frame drew of what can move: each node and named part drawn, with its box and opacity, in the window or
/// out of it, as the web's capture reads every element not `display: none`.
fn read(published: &Published) -> Vec<(Key, Row)> {
    let mut read = Vec::new();
    // One hidden isn't painted: it is as faded as what it is in, as the web reads it.
    let around = |mut above: Option<observe::Above>| {
        while let Some(at) = above {
            match at {
                observe::Above::Node(at) => {
                    let node = published.nodes.get(at)?;
                    if node.painted {
                        return Some(node.opacity);
                    }
                    above = node.above;
                }
                observe::Above::Part(at) => {
                    let part = published.parts.get(at)?;
                    if part.painted {
                        return Some(part.opacity);
                    }
                    above = part.above;
                }
            }
        }
        None
    };
    for node in &published.nodes {
        read.push((
            Key::Node(node.id),
            Row {
                bounds: node.bounds,
                opacity: match node.painted {
                    true => node.opacity,
                    false => around(node.above).unwrap_or(node.opacity),
                },
                looped: None,
                colours: node.said.as_ref().map(|said| (said.background, said.color)),
                alias: node.said.as_ref().and_then(|said| said.part),
                laid: node.laid,
                moves: node.said.as_ref().and_then(|said| said.moves),
                styled: false,
            },
        ));
    }
    for (part, key) in published.parts.iter().zip(part_keys(published)) {
        read.push((
            key,
            Row {
                bounds: part.bounds,
                opacity: match part.painted {
                    true => part.opacity,
                    false => around(part.above).unwrap_or(part.opacity),
                },
                looped: part.looped,
                colours: part.colours,
                alias: None,
                laid: part.laid,
                moves: part.moves,
                styled: part.styled,
            },
        ));
    }
    read
}

/// The motion capture's host: the test app's window, with the clock's ticks split at each sample.
struct Sampled<'a, 'b> {
    tree: &'b mut Tree<'a>,
    recorder: &'b mut Recorder,
    /// Whether nothing was done to the window since the clock last moved.
    ticked: bool,
    /// Where the clock stops for good (held.json), and the page with it.
    held: Option<Duration>,
}

impl Host for Sampled<'_, '_> {
    /// What the play does at a time, and what it starts, shows on the web at the next frame after. Here it is drawn as
    /// it is done, so a motion it starts is told it is that frame already ([`Recorder::showing`]), while a timer it
    /// starts runs from now. A frame the clock brought is drawn when it is.
    fn apply(&mut self, op: &Op) -> Result<plays::Done> {
        if self.held.is_some_and(|at| self.recorder.now >= at) {
            return Ok(plays::Done::default());
        }
        if let Op::Tick(by) = op {
            self.ticked = true;
            self.recorder.changed = false;
            let left = self.held.map(|at| at - self.recorder.now);
            let by = left.map_or(*by, |left| left.min(*by));
            // To a frame, which is drawn before a timer due with it rings.
            let to = self.recorder.now + by;
            match frame_from(to, false) == to {
                true => self.recorder.advance_to_frame(by, self.tree)?,
                false => self.recorder.advance(by, self.tree)?,
            }
            return Ok(plays::Done {
                changed: self.recorder.changed,
                ..plays::Done::default()
            });
        }
        // Focus a play puts somewhere before anything else is there in the story's first frame: a script runs on until it
        // first waits, as each act of user-event's does.
        if self.recorder.samples.is_empty() {
            match op {
                Op::Focus(_) | Op::Frame | Op::Park => return self.tree.apply(op),
                _ => self.recorder.sample(self.tree)?,
            }
        }
        let now = self.recorder.now;
        let due = matches!(op, Op::Frame) && self.ticked && frame_from(now, false) == now;
        self.ticked &= matches!(op, Op::Frame);
        let tree = &mut *self.tree;
        // A step of the play is taken once its time's frame has been drawn.
        let after = (!due).then_some(true);
        let done = self.recorder.showing(after, None, || tree.apply(op))?;
        self.note(op);
        Ok(done)
    }

    fn published(&self) -> &Published {
        self.tree.published()
    }

    fn next_frame(&self) -> Duration {
        frame_from(self.recorder.now, true) - self.recorder.now
    }

    /// Drawn after a step, the page is the next frame's: what came with the step, or was fading in, is that far on.
    fn draw_now(&mut self) -> Result<()> {
        self.tree.apply(&Op::Frame).map(drop)
    }
}

impl Sampled<'_, '_> {
    /// Notes an input among the interactions, and a frame's boxes.
    fn note(&mut self, op: &Op) {
        let t = (self.recorder.now.as_secs_f64() * 1000.).round();
        let said = match op {
            Op::Input(PlatformInput::MouseDown(_)) => json!({ "t": t, "kind": "press" }),
            Op::Input(PlatformInput::MouseUp(_)) => json!({ "t": t, "kind": "release" }),
            Op::Keystroke(keystroke) => json!({ "t": t, "kind": "key", "key": keystroke.key }),
            // Nothing is where it stands while the page is moved for a press.
            Op::Frame if crate::frame::raised() => return,
            Op::Frame => return self.recorder.watch(self.tree.published()),
            _ => return,
        };
        self.recorder.interactions.push(said);
    }
}

/// The story's motion, as `motion.json` has it, where anything moved: from its first frame, through its play, or, of a
/// play that `stopped` at a step, through those before it, as the web's.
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
    stopped: Option<usize>,
) -> Result<Option<Value>> {
    // Loops run while it samples, as the web's run, without asking for frames: it draws one every 1/60 s itself. A
    // play presses as the web's motion capture presses, through user-event: no part shows the pointer.
    struct Sampling;
    impl Drop for Sampling {
        fn drop(&mut self) {
            althar_kit::foundations::loops::sample(false);
            althar_kit::foundations::loops::unseen(false);
            althar_kit::foundations::loops::hold(true);
            althar_kit::control::unfelt_pointer(false);
        }
    }
    althar_kit::foundations::loops::hold(false);
    althar_kit::foundations::loops::sample(true);
    althar_kit::foundations::loops::unseen(true);
    althar_kit::control::unfelt_pointer(true);
    let _sampling = Sampling;
    let (window, story_root) = open_in_tree(cx, drawing.clone(), story, shown, viewport, scale)?;
    let held = crate::capture::held(&story.id);
    let mut recorder = Recorder {
        now: Duration::ZERO,
        began: cx.executor().now(),
        samples: Vec::new(),
        rest: HashMap::new(),
        seen: Vec::new(),
        behind: Duration::ZERO,
        interactions: Vec::new(),
        asked: 0,
        changed: false,
        ran_on: false,
        held: held.is_some(),
        parents: HashMap::new(),
        names: HashMap::new(),
        steps: HashMap::new(),
        runs: HashMap::new(),
        places: HashMap::new(),
        inks: HashMap::new(),
        here: HashSet::new(),
        gone: HashSet::new(),
        again: 0,
        leaving: Default::default(),
        page: None,
        altered: false,
    };
    // The trigger: the story's first frame, sampled once its play has done what it does before it waits.
    let mut tree = Tree::new(cx, window);
    tree.apply(&Op::Frame)?;
    althar_kit::foundations::loops::unseen(false);
    let played = plays::has_play(story)?;
    {
        // The tree stays the play's, with what it last published: a new one has published nothing, and a story
        // that settles during its play, with all the samples taken, would then have no nodes to write.
        let host = Sampled {
            tree: &mut tree,
            recorder: &mut recorder,
            ticked: false,
            held,
        };
        plays::play_in(story, &drawing, story_root, host, viewport, stopped)?;
    }
    if recorder.samples.is_empty() {
        recorder.sample(&mut tree)?;
    }
    // Then a frame every 1/60 s, and the samples due, until nothing moves: as a sample since the play ended shows it, or
    // what its last step brought would never be sampled.
    let ended = recorder.now;
    let mut frames = frames_by(recorder.now);
    let settled = loop {
        // Read where its clock stops, and no further (held.json).
        if held.is_some_and(|at| recorder.now >= at) {
            break false;
        }
        let since = (recorder.samples.last())
            .is_some_and(|(at, _)| Duration::from_millis(*at) + Duration::from_millis(1) > ended);
        if since && recorder.samples.len() >= TIMES.len() && recorder.still() {
            break true;
        }
        if recorder.next_sample() > CAP {
            break false;
        }
        let frame = frame_time(frames + 1).saturating_sub(recorder.now);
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
            recorder.advance_to_frame(frame, &mut tree)?;
            if recorder.samples.len() == sampled {
                tree.apply(&Op::Frame)?;
                recorder.watch(tree.published());
            }
            frames += 1;
        }
    };
    if held.is_none() {
        // The web finishes what still runs before it reads where each thing rests, letting the clock go on for the cap
        // while a new transition keeps starting (a countdown's bar, a second at a time) and then ending that one: here the
        // clock runs on to just short of the next second.
        // A timer due at the last sample rings first; one due a frame after it too where the play pressed something,
        // which on the web runs on past the last sample.
        let due = match recorder.interactions.is_empty() {
            true => Duration::ZERO,
            false => Duration::from_millis(18),
        };
        recorder.tick(due, &mut tree)?;
        recorder.now += due;
        // What a script moves, frame after frame, is read where it is, as nothing there finishes it.
        if tree.apply(&Op::Frame)?.ending > 0 {
            let until = recorder.now - due + Duration::from_millis(CAP + 980);
            let frame = frame_time(1);
            recorder.ran_on = true;
            while recorder.now < until {
                recorder.tick(frame, &mut tree)?;
                recorder.now += frame;
                tree.apply(&Op::Frame)?;
                recorder.watch(tree.published());
            }
        }
        althar_kit::foundations::loops::hold(true);
        // What still eases is there at once, as the web finishes it before it reads where each thing rests.
        althar_kit::foundations::loops::unseen(true);
        tree.apply(&Op::Frame)?;
        althar_kit::foundations::loops::unseen(false);
    }
    recorder.rest = read(tree.published()).into_iter().collect();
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
        .update_window(window, |_, window, cx| crate::capture::close(window, cx))?;
    cx.run_until_parked();
    Ok(file(&recorder, played, settled, &here, !same, root, scale))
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
    scale: f32,
) -> Option<Value> {
    let index: HashMap<u64, usize> = nodes
        .iter()
        .enumerate()
        .map(|(at, node)| (node.id, at))
        .collect();
    // The part a node goes by, as it was last drawn.
    let alias = |key: &Key| {
        recorder
            .samples
            .iter()
            .rev()
            .find_map(|(_, read)| read.get(key).and_then(|row| row.alias))
    };
    // The web numbers parts of one name among those that move (`handle::after`, `handle::after#2`), in the order
    // they were first drawn: a part that stays still takes no number.
    // A part kept by what it is goes by the name it was last drawn with, as the web names an element where it
    // settles.
    let mut renamed: HashMap<&Key, String> = HashMap::new();
    let mut counted: HashMap<String, usize> = HashMap::new();
    for key in &recorder.seen {
        let base = match key {
            Key::Part(_) => match recorder.names.get(key) {
                Some(name) => of_its_host(recorder, key, name),
                None => continue,
            },
            // A node gone by the end isn't one of the case's: the web names it as a part, by its class, where the kit
            // says it (an overlay's panel).
            Key::Node(id) => match alias(key) {
                Some(name) if index.contains_key(id) => {
                    // One of the case's goes by its index, and is one of its class's all the same.
                    if moves_itself(recorder, key) {
                        *counted.entry(name.to_owned()).or_default() += 1;
                    }
                    continue;
                }
                Some(name) => name.to_owned(),
                None => continue,
            },
        };
        if moves_itself(recorder, key) {
            let count = counted.entry(base.clone()).or_default();
            *count += 1;
            let numbered = match *count {
                1 => base,
                nth => format!("{base}#{nth}"),
            };
            renamed.insert(key, numbered);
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
                (None, Some(_)) => {
                    let name = &renamed[key];
                    json!({ "part": name, "what": name, "gone": true })
                }
                (None, None) => continue,
            },
            Key::Part(_) => {
                let name = &renamed[key];
                let mut item = json!({ "part": name, "what": name });
                if !stays {
                    item["gone"] = json!(true);
                }
                item
            }
        };
        items.push(item);
        // Where it rests: once everything has settled, each loop held at its start; or, gone by the end, as last drawn,
        // its box as laid out, which the web reads a gone element's own transform against.
        let mut rest = (recorder.rest.get(key).copied()).unwrap_or(**drawn.last()?);
        if !stays {
            rest.bounds = rest.laid;
            // Its own move is laid out by the whole device pixels of it, and painted by the rest (`motion::Moved::whole`).
            if let Some(moves) = rest.moves {
                let size = rest.laid.size;
                let whole = |at: usize, side: Pixels| {
                    px(
                        ((moves.shift[at] + moves.shift[at + 2] * f32::from(side)) * scale).trunc()
                            / scale,
                    )
                };
                rest.bounds.origin -= point(whole(0, size.width), whole(1, size.height));
            }
            // In something still scaled as it went (a card that shrinks away), it is read there, its own move alone undone.
            // What left its list is scaled by the list, itself.
            // One that only loops, as a dot that pulses, has the scale of its loop as its own.
            let pulses = (rest.looped)
                .filter(|looped| !looped.pseudo)
                .and_then(|looped| looped.scale);
            let moves = match (rest.moves, pulses) {
                (moves, Some(scale)) if moves.is_none_or(|moves| moves.scale == 1.) => {
                    Some(Moves {
                        scale,
                        ..moves.unwrap_or_default()
                    })
                }
                (moves, _) => moves,
            };
            // One whose own scale isn't said: what it is in is, by how that was scaled as it was last drawn.
            let shrunk = (recorder.samples.iter().rev())
                .find(|(_, read)| read.contains_key(key))
                .and_then(|(_, read)| {
                    std::iter::successors(recorder.parents.get(key), |one| {
                        recorder.parents.get(*one)
                    })
                    .take(64)
                    .filter_map(|above| read.get(above))
                    .filter(|above| above.laid.size.width > px(0.))
                    .map(|above| above.bounds.size.width / above.laid.size.width)
                    .find(|scale| (*scale - 1.).abs() > 0.0005 && *scale > 0.)
                });
            let own = moves.filter(|moves| moves.shift != [0.; 4] || moves.scale != 1.);
            let moves = match (own, shrunk, drawn.last()) {
                (None, Some(shrunk), Some(last)) if rest.looped.is_some_and(|one| !one.pseudo) => {
                    let whole = f32::from(last.laid.size.width) * shrunk;
                    Some(Moves {
                        scale: f32::from(last.bounds.size.width) / whole.max(f32::EPSILON),
                        ..Moves::default()
                    })
                }
                _ => moves,
            };
            if let (Some(moves), Some(last)) = (moves, drawn.last())
                && !recorder.leaving.contains(key)
            {
                let side = f32::from(last.laid.size.width) * moves.scale;
                let around = f32::from(last.bounds.size.width) / side.max(f32::EPSILON);
                if side > 0. && (around - 1.).abs() > 0.0005 {
                    let size = last.laid.size;
                    let by = |at: usize, side: Pixels| {
                        px((moves.shift[at] + moves.shift[at + 2] * f32::from(side)) * around)
                    };
                    rest.bounds = Bounds::centered_at(
                        last.bounds.center() - point(by(0, size.width), by(1, size.height)),
                        size.map(|side| side * around),
                    );
                }
            }
            // With no move of its own, what moves it by less than a pixel is what it is in, painted that much on from where
            // it is laid out.
            let own =
                |moves: Moves| moves.shift != [0.; 4] || moves.scale != 1. || moves.turns != 0.;
            if !rest.moves.is_some_and(own)
                && let Some(last) = drawn.last()
                && last.bounds.size == last.laid.size
            {
                let by = last.bounds.origin - last.laid.origin;
                if by.x.abs() < px(1.) && by.y.abs() < px(1.) {
                    rest.bounds = last.bounds;
                }
            }
            // A pseudo-element's own transform is all the web reads of it: gone, it rests at none.
            if rest.looped.is_some_and(|looped| looped.pseudo) {
                rest.bounds = drawn.last()?.bounds;
                rest.moves = rest.moves.map(|_| Moves::default());
            }
        }
        // What was drawn round it then: gone, as the last sample that drew it has it.
        let held = (recorder.samples.iter().rev())
            .map(|(_, read)| read)
            .find(|read| !stays && read.contains_key(key))
            .unwrap_or(&recorder.rest);
        moving.push((key, rest, held, stays));
    }
    // Nothing moved, or only what a script's style puts elsewhere, which alone has the web take no motion of a story.
    let scripted = |key: &Key| {
        let mut rows = (recorder.samples.iter()).filter_map(|(_, read)| read.get(key));
        rows.any(|row| row.moves.is_some_and(|moves| moves.scripted))
    };
    if moving.iter().all(|(key, ..)| scripted(key)) {
        return None;
    }
    let keyed = |key: &Key| match key {
        Key::Node(id) => match index.get(id) {
            Some(at) => json!({ "index": at }),
            None => json!({ "part": renamed[key] }),
        },
        Key::Part(_) => json!({ "part": renamed[key] }),
    };
    // What turns, as its own style has it: the web gives the angle of those alone, and their scale by their own transform.
    let turns: HashSet<&Key> = moving
        .iter()
        .map(|(key, ..)| *key)
        .filter(|key| {
            let mut all = recorder
                .samples
                .iter()
                .filter_map(|(_, read)| Some(read.get(*key)?.moves?.turns));
            all.next()
                .is_some_and(|first| all.any(|turned| (turned - first).abs() > 0.0001))
        })
        .collect();
    // What a component turns, likewise, where its turn changed.
    let turning: HashSet<&Key> = moving
        .iter()
        .map(|(key, ..)| *key)
        .filter(|key| {
            let mut all =
                (recorder.samples.iter()).filter_map(|(_, read)| read.get(*key)?.looped?.rotate);
            all.next()
                .is_some_and(|first| all.any(|turned| (turned - first).abs() > 0.01))
        })
        .collect();
    let samples: Vec<Value> = recorder
        .samples
        .iter()
        .map(|(t, read)| {
            let drawn: Vec<Value> = moving
                .iter()
                .filter_map(|(key, rest, held, stays)| {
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
                    let turned_by = row.moves.map_or(0., |moves| moves.turns);
                    // A loop's own scale and opacity are its keyframes', as the web reads a transform's own.
                    // A pseudo-element's are its own transform's alone, as the web reads them: what scales or moves
                    // the part it is in (a panel's entrance) isn't its move.
                    let (scale, opacity) = (
                        match looped.scale {
                            Some(own) if !stays && looped.pseudo => {
                                own * looped.starts.unwrap_or(1.)
                            }
                            // Where the clock stopped for good, against the size its round had got to there.
                            Some(own) if recorder.held => {
                                let stopped = rest.looped.and_then(|looped| looped.scale);
                                own / stopped.filter(|scale| *scale > 0.).unwrap_or(1.)
                            }
                            Some(own) => own,
                            None if looped.pseudo || turning.contains(key) => 1.,
                            None => scale,
                        },
                        row.opacity * looped.opacity.unwrap_or(1.),
                    );
                    // What an own transform moves by, across and down.
                    let by = |moves: Moves, size: Size<Pixels>| {
                        let along = |at: usize, side: Pixels| {
                            moves.shift[at] + moves.shift[at + 2] * f32::from(side)
                        };
                        (along(0, size.width), along(1, size.height))
                    };
                    let (dx, dy) = match (looped.pseudo, row.moves, rest.moves) {
                        // A pseudo-element has no box on the web, which reads only its own transform.
                        (true, Some(now), Some(then)) => {
                            let (to, from) = (by(now, row.laid.size), by(then, rest.laid.size));
                            (to.0 - from.0, to.1 - from.1)
                        }
                        // A loop that says where its round starts says its own move from there: what a change of its
                        // size moves it by too.
                        (true, ..)
                            if looped.from != (0., 0.)
                                && let Some((across, down)) = looped.shift =>
                        {
                            // Gone by the end, it rests at no move at all, as the web reads it.
                            let (now, then) = match stays {
                                true => (row.laid.size, rest.laid.size),
                                false => (row.laid.size, Size::default()),
                            };
                            // Where the clock stopped for good, it rests wherever its round had got to.
                            let stopped = (recorder.held && *stays)
                                .then(|| rest.looped.and_then(|looped| looped.shift))
                                .flatten()
                                .unwrap_or_default();
                            (
                                across * f32::from(now.width)
                                    + looped.from.0 * f32::from(now.width - then.width)
                                    - stopped.0 * f32::from(rest.laid.size.width),
                                down * f32::from(now.height)
                                    + looped.from.1 * f32::from(now.height - then.height)
                                    - stopped.1 * f32::from(rest.laid.size.height),
                            )
                        }
                        // One a component draws: where it is in what holds it, against where it rests there, whatever
                        // moves and scales what holds it meanwhile.
                        (true, ..) => {
                            let within = |row: &Row, read: &HashMap<Key, Row>| {
                                let at = centre(row.bounds);
                                let parent = recorder.parents.get(key);
                                match parent.and_then(|parent| read.get(parent)) {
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
                            let (now, then) = (within(row, read), within(rest, held));
                            (now.0 - then.0, now.1 - then.1)
                        }
                        _ => (here.0 - there.0, here.1 - there.1),
                    };
                    // What turns, and a pseudo-element, are scaled as their own transforms say.
                    let scale = match (row.moves, rest.moves) {
                        (Some(now), Some(then)) if turns.contains(key) || looped.pseudo => {
                            now.scale / then.scale.max(f32::EPSILON)
                        }
                        _ => scale,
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
                    // As the web reads a turn from its matrix: within half a turn either way.
                    let degrees = looped
                        .rotate
                        .or_else(|| turns.contains(key).then_some(turned_by * 90.));
                    if let Some(degrees) = degrees {
                        let degrees = match looped.rotate {
                            Some(degrees) => degrees,
                            None => 180. - (180. - degrees).rem_euclid(360.),
                        };
                        entry["rotate"] = json!(round(degrees, 100.));
                    }
                    // A pseudo-element has no box the web can read; a part turned is boxed as a browser boxes it,
                    // round its turned corners, and one a transition scales, scaled: one that loops says the box
                    // it is drawn in.
                    if !looped.pseudo {
                        let drawn = turned(row.bounds, degrees.unwrap_or(turned_by * 90.));
                        let drawn = match looped.scale.filter(|_| looped.settles) {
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

/// A pseudo-element's name, which goes by its element's as that was last drawn, though it went before its element's classes
/// changed: the sheen of a step since done (`now i::after`) is `done i::after`.
fn of_its_host(recorder: &Recorder, key: &Key, name: &str) -> String {
    let host = (recorder.parents.get(key)).and_then(|host| recorder.names.get(host));
    if let (Some((was, pseudo)), Some(host)) = (name.split_once("::"), host)
        && let (Some((_, tag)), Some((_, same))) = (was.rsplit_once(' '), host.rsplit_once(' '))
        && tag == same
    {
        return format!("{host}::{pseudo}");
    }
    name.to_owned()
}

/// Whether a thing moved by its own opacity or transform, not only with a node around it, as the web lists what moves:
/// its opacity against its parent's changed, or its box did, other than where its parent's move and scale took it.
fn moves_itself(recorder: &Recorder, key: &Key) -> bool {
    // Nothing to see move: out of sight the whole while, as what a shut fold holds.
    if (recorder.samples.iter())
        .filter_map(|(_, read)| read.get(key))
        .all(|row| row.opacity * row.looped.and_then(|looped| looped.opacity).unwrap_or(1.) == 0.)
    {
        return false;
    }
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
    // Drawn in one sample alone, and gone since: nothing says it moved.
    let stays = (recorder.samples.last()).is_some_and(|(_, read)| read.contains_key(key));
    if pairs.len() == 1 && !stays {
        return false;
    }
    // One still easing its size when the samples ended (a countdown's bar) rests at another than it was sampled at.
    if let (Some((row, _)), Some(rest)) = (pairs.last(), recorder.rest.get(key))
        && recorder.ran_on
        && row.styled
        && row.laid.size.width != rest.laid.size.width
    {
        return true;
    }
    // What the kit's CSS engine draws, it says itself, as the web's capture reads an element's own style: its own opacity
    // and transform changed, or its size or its colours did where an animation or a transition of its own ran.
    if let Some(own) = moves_as_styled(&pairs, matches!(key, Key::Node(_))) {
        let styled = pairs.iter().all(|(row, _)| row.styled);
        // One a component names, that the engine draws and eases nothing of, was laid out anew: a card that grew by
        // what a choice in it opened. What a component sizes or moves itself says so (`sized_part`).
        let still = pairs
            .iter()
            .all(|(row, _)| row.looped.is_none() && row.moves.is_some_and(|moves| !moves.ran))
            && pairs
                .windows(2)
                .all(|two| two[0].0.opacity == two[1].0.opacity);
        if own || styled || still {
            return own;
        }
    }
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
    // What loops for ever moves of itself, whatever holds it, where its round turns, scales, fades or moves it: one
    // that moves back as far as what holds it moves on stands where it stood (the words under a sheen).
    if pairs
        .iter()
        .any(|(row, _)| row.looped.is_some_and(|looped| looped != Looped::default()))
    {
        return pairs.windows(2).any(|two| {
            differ(two[0].0, two[1].0)
                || matches!((&two[0].0.moves, &two[1].0.moves), (Some(a), Some(b)) if a.shift != b.shift)
        });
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
    // Its own colours, which nothing around it changes for it, where they eased: through the colours between,
    // frame after frame, as a transition takes them. Ones that changed at once (a box ticked, a state forced) were
    // painted anew, as a box laid out anew is, and the web lists no such thing.
    let colours = |row: &Row| row.colours.map(|(b, c)| (hex(b), c.map(|c| hex(Some(c)))));
    if pairs
        .windows(2)
        .any(|two| colours(two[0].0) != colours(two[1].0))
        && recorder.inks.get(key).is_none_or(|(_, _, ran)| *ran)
    {
        return true;
    }
    // What layout alone took along didn't move of itself.
    if carried(recorder, key) || put_elsewhere(recorder, key, &pairs) {
        return false;
    }
    // A node whose box jumps where the layout changes (a press opens what's under it) and stays: no transition or
    // animation of its own moves it, as one would frame after frame, through boxes between where it was and where it
    // goes (a box that changed in one frame alone was laid out anew). A named part is named for what its own CSS
    // moves, which the web lists however it moves (a fold that opens at once).
    let boxes: Vec<_> = pairs.iter().map(|(row, _)| row.bounds).collect();
    let between = boxes
        .windows(3)
        .any(|three| three[1] != three[0] && three[1] != three[2]);
    let once = recorder
        .steps
        .get(key)
        .is_some_and(|(_, changed)| *changed == 1);
    // An engine's part (a bar of a track that narrowed) moved once was laid anew too; a part a component names is
    // named for what its own CSS moves, which the web lists however it moves (a fold that opens at once).
    let laid_anew = match key {
        Key::Node(_) => !between || once,
        Key::Part(_) => once && pairs.iter().all(|(row, _)| row.styled),
    };
    if laid_anew {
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
    // Whether its own size or offsets ever ran, frame after frame, where it was laid out.
    let ran = recorder.places.get(key).is_some_and(|(_, _, ran)| *ran);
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
        let off = |predicted: (f32, f32, f32, f32)| {
            (x - predicted.0).abs() > 0.05
                || (y - predicted.1).abs() > 0.05
                || (w - predicted.2).abs() > 0.05
                || (h - predicted.3).abs() > 0.05
        };
        if !off(predicted) {
            return false;
        }
        // Not where its parent's move puts it from where both settle. Where it was laid out otherwise in this frame
        // (a popup's first, before it is placed and its rows measured) and painted just there, as its parent's
        // move and scale carry what the parent holds, the layout was done anew: no style of its own changed,
        // and the web lists no such thing.
        let (lx, ly, lw, lh) = (
            f32::from(row.laid.origin.x),
            f32::from(row.laid.origin.y),
            f32::from(row.laid.size.width),
            f32::from(row.laid.size.height),
        );
        let (plx, ply, plw) = (
            f32::from(parent.laid.origin.x),
            f32::from(parent.laid.origin.y),
            f32::from(parent.laid.size.width),
        );
        let carried = if plw > 0. { qw / plw } else { 1. };
        let as_laid = (
            qx + (lx - plx) * carried,
            qy + (ly - ply) * carried,
            lw * carried,
            lh * carried,
        );
        ran || off(as_laid)
    })
}

/// Whether what the kit's CSS engine draws moved of itself, by what the engine says of it; `None` of anything else.
fn moves_as_styled(pairs: &[(&Row, Option<&Row>)], node: bool) -> Option<bool> {
    let said: Vec<(Moves, &Row)> = pairs
        .iter()
        .filter_map(|(row, _)| Some((row.moves?, *row)))
        .collect();
    let near = |one: f32, two: f32| (one - two).abs() < 0.0005;
    if said.iter().any(|(moves, _)| moves.plays) {
        return Some(true);
    }
    // What its component places by its style: put elsewhere in what holds it, or sized otherwise, at once or not.
    if said.iter().any(|(moves, _)| moves.scripted) {
        let places = pairs.iter().map(|(row, parent)| {
            let within = parent.map_or_else(Default::default, |parent| parent.laid.origin);
            (row.laid.origin - within, row.laid.size)
        });
        let places: Vec<_> = places.collect();
        let styles = said.windows(2).any(|two| {
            let (one, other) = (two[0].0, two[1].0);
            (one.shift, one.scale, one.turns) != (other.shift, other.scale, other.turns)
        });
        let apart = |one: Pixels, two: Pixels| (one - two).abs() >= px(0.05);
        let moved = places.windows(2).any(|two| {
            let ((a, one), (b, other)) = (two[0], two[1]);
            apart(a.x, b.x)
                || apart(a.y, b.y)
                || apart(one.width, other.width)
                || apart(one.height, other.height)
        });
        if moved || styles {
            return Some(true);
        }
    }
    let ran = said.iter().any(|(moves, _)| moves.ran);
    let (first, row) = said.first()?;
    // A press fades a thing at once from the first sample on. Where it is drawn, and how large, is read from the frame
    // after: a first measure puts it there at once, as the web's page lays itself out before it is read. A move that runs
    // is under way in the samples that follow.
    let settled = match said.len() {
        0..=2 => &said[..],
        _ => &said[1..],
    };
    let (from, placed) = settled.first()?;
    let faded = (said.iter()).any(|(moves, _)| !near(moves.opacity, first.opacity));
    let put = settled.iter().any(|(moves, _)| {
        !near(moves.scale, from.scale)
            || !near(moves.turns, from.turns)
            || !near(moves.left, from.left)
            || (moves.shift.iter().zip(from.shift)).any(|(one, two)| !near(*one, two))
    });
    let colours = |row: &Row| row.colours.map(|(b, c)| (hex(b), c.map(|c| hex(Some(c)))));
    let ink = colours(row);
    let size = |row: &Row| {
        let size = row.laid.size;
        (f32::from(size.width), f32::from(size.height))
    };
    // A node's size only from there too: words a press changes give it another at once, whatever of its colours eases
    // meanwhile. A field its component sizes to its words, and a part, named for what its own CSS moves (a fold that
    // opens at once), have it from the first.
    let whole = !node || first.sized;
    let (width, height) = size(if whole { row } else { placed });
    let sized = (if whole { &said[..] } else { settled })
        .iter()
        .any(|(_, other)| {
            let (wide, tall) = size(other);
            !near(wide, width) || !near(tall, height)
        });
    let inked = (said.iter()).any(|(moves, other)| !moves.sized && colours(other) != ink)
        && (said.iter()).any(|(moves, _)| moves.ran && moves.inks);
    Some(faded || put || (ran && sized) || inked)
}

/// Whether a thing was only put elsewhere by the layout: it kept its size, it is painted where it is laid out as
/// far from it as ever (no move of its own), and its box never changed a frame after it had, as an animation's
/// does: it went at once where what opened or shut beside it left it (a composer under a panel that opens above
/// it). The web reads a thing's own style, which such a shift never changes, so it lists no such thing.
fn put_elsewhere(recorder: &Recorder, key: &Key, pairs: &[(&Row, Option<&Row>)]) -> bool {
    let near = |one: Pixels, two: Pixels| (f32::from(one) - f32::from(two)).abs() < 0.05;
    let Some((first, _)) = pairs.first() else {
        return false;
    };
    let own = |row: &Row| row.bounds.origin - row.laid.origin;
    let kept = pairs.iter().all(|(row, _)| {
        near(row.bounds.size.width, first.bounds.size.width)
            && near(row.bounds.size.height, first.bounds.size.height)
            && near(own(row).x, own(first).x)
            && near(own(row).y, own(first).y)
    });
    kept && !recorder.runs.get(key).is_some_and(|(_, ran)| *ran)
}

/// Whether a thing only went where layout took it: it kept its size, and each time it moved, something drawn wholly
/// before it (above it, or to its left) grew by as much between the same two samples, as the rows under a fold go
/// down when it opens. The web lists no such thing, whose own style never changed; only what grew.
fn carried(recorder: &Recorder, key: &Key) -> bool {
    let near = |one: f32, two: f32| (one - two).abs() < 0.05;
    let at = |row: &Row| {
        (
            f32::from(row.bounds.origin.x),
            f32::from(row.bounds.origin.y),
            f32::from(row.bounds.size.width),
            f32::from(row.bounds.size.height),
        )
    };
    let mut moved = false;
    for two in recorder.samples.windows(2) {
        let (Some(was), Some(is)) = (two[0].1.get(key), two[1].1.get(key)) else {
            continue;
        };
        let ((x, y, w, h), (to_x, to_y, to_w, to_h)) = (at(was), at(is));
        if !near(w, to_w) || !near(h, to_h) {
            return false;
        }
        let (dx, dy) = (to_x - x, to_y - y);
        if near(dx, 0.) && near(dy, 0.) {
            continue;
        }
        moved = true;
        let pushed = two[0].1.iter().any(|(other, before)| {
            let Some(after) = two[1].1.get(other).filter(|_| other != key) else {
                return false;
            };
            let ((left, top, width, height), (_, _, to_width, to_height)) = (at(before), at(after));
            near(to_width - width, dx)
                && near(to_height - height, dy)
                && (near(dy, 0.) || top + height <= y + 0.05)
                && (near(dx, 0.) || left + width <= x + 0.05)
        });
        if !pushed {
            return false;
        }
    }
    moved
}

/// Whether what was laid out at `one` is what stands at `two`, less than a pixel off: a copy is put where it was drawn, its
/// slide rounded.
fn stands_there(one: Bounds<Pixels>, two: Bounds<Pixels>) -> bool {
    let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() < 0.5;
    near(one.origin.x, two.origin.x)
        && near(one.origin.y, two.origin.y)
        && near(one.size.width, two.size.width)
        && near(one.size.height, two.size.height)
}

/// Whether two boxes differ by more than their rounding.
fn boxes_differ(one: Bounds<Pixels>, two: Bounds<Pixels>) -> bool {
    let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() < 0.005;
    !near(one.origin.x, two.origin.x)
        || !near(one.origin.y, two.origin.y)
        || !near(one.size.width, two.size.width)
        || !near(one.size.height, two.size.height)
}

/// Whether two samples of a thing differ by more than their rounding.
fn differ(one: &Row, two: &Row) -> bool {
    (one.opacity - two.opacity).abs() >= 0.0005
        || boxes_differ(one.bounds, two.bounds)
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

    use serde_json::Value;

    use super::{Key, Recorder, Row, capture, moves_itself};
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
            moves: None,
            styled: false,
        };
        let key = Key::Node(1);
        let recorded = |heights: &[f32]| Recorder {
            now: std::time::Duration::ZERO,
            began: std::time::Instant::now(),
            samples: heights
                .iter()
                .enumerate()
                .map(|(at, height)| (at as u64 * 16, HashMap::from([(key.clone(), row(*height))])))
                .collect(),
            rest: Default::default(),
            seen: vec![key.clone()],
            behind: Default::default(),
            ran_on: false,
            held: false,
            interactions: Vec::new(),
            asked: 0,
            changed: false,
            parents: HashMap::new(),
            names: Default::default(),
            steps: Default::default(),
            runs: Default::default(),
            places: Default::default(),
            inks: Default::default(),
            here: Default::default(),
            gone: Default::default(),
            again: 0,
            leaving: Default::default(),
            page: None,
            altered: false,
        };
        assert!(!moves_itself(&recorded(&[100., 300., 300., 300.]), &key));
        assert!(moves_itself(&recorded(&[100., 200., 300., 300.]), &key));
    }

    /// An element whose `left` eases is moving of itself, as its offset is: the web lists a switch's thumb.
    #[test]
    fn an_eased_left_is_a_move() {
        use althar_kit::observe::Moves;

        let row = |left: f32| Row {
            bounds: Bounds::default(),
            opacity: 1.,
            looped: None,
            colours: None,
            alias: None,
            laid: Bounds::default(),
            moves: Some(Moves {
                left,
                ran: true,
                ..Default::default()
            }),
            styled: false,
        };
        let (still, gone, same) = (row(0.), row(8.), row(0.));
        assert_eq!(
            super::moves_as_styled(&[(&still, None), (&gone, None)], false),
            Some(true)
        );
        assert_eq!(
            super::moves_as_styled(&[(&still, None), (&same, None)], false),
            Some(false)
        );
    }

    /// What a growing box pushes down is carried by layout, and isn't listed as moving, as the web lists only what
    /// grew: a fold that opens over the row under it. A row that moves by itself, with nothing growing before it, is.
    #[test]
    fn what_layout_carries_along_does_not_move_of_itself() {
        let row = |y: f32, height: f32| Row {
            bounds: Bounds::new(gpui_kit::point(px(0.), px(y)), size(px(200.), px(height))),
            opacity: 1.,
            looped: None,
            colours: None,
            alias: None,
            laid: Bounds::new(gpui_kit::point(px(0.), px(y)), size(px(200.), px(height))),
            moves: None,
            styled: false,
        };
        let (fold, under, slid) = (Key::Part(0), Key::Node(1), Key::Node(2));
        // The fold opens by 112.25 px at once, the row under it goes down by as much; another row slides up 40 px.
        let sample = |t: u64, open: f32, up: f32| {
            let read = [
                (fold.clone(), row(28., open)),
                (under.clone(), row(28. + open, 28.)),
                (slid.clone(), row(400. - up, 28.)),
            ];
            (t, read.into_iter().collect())
        };
        let recorder = Recorder {
            now: Default::default(),
            began: std::time::Instant::now(),
            samples: vec![
                sample(0, 0., 0.),
                sample(16, 112.25, 20.),
                sample(33, 112.25, 40.),
            ],
            rest: Default::default(),
            seen: vec![fold.clone(), under.clone(), slid.clone()],
            behind: Default::default(),
            ran_on: false,
            held: false,
            interactions: Vec::new(),
            asked: 0,
            changed: false,
            parents: Default::default(),
            names: Default::default(),
            steps: Default::default(),
            // The row that slides changed frame after frame; the others at once.
            runs: [(slid.clone(), (std::time::Duration::from_millis(33), true))]
                .into_iter()
                .collect(),
            places: Default::default(),
            inks: Default::default(),
            here: Default::default(),
            gone: Default::default(),
            again: 0,
            leaving: Default::default(),
            page: None,
            altered: false,
        };
        assert!(moves_itself(&recorder, &fold));
        assert!(!moves_itself(&recorder, &under));
        assert!(moves_itself(&recorder, &slid));
        // A row the layout puts elsewhere at once, with nothing recorded growing before it (a panel no part names
        // opened above it), didn't move of itself either.
        let put = Recorder {
            runs: Default::default(),
            ..recorder
        };
        assert!(!moves_itself(&put, &slid));
    }

    /// A story's `motion.json`, as the capture writes it, its play taken up to the step it `stopped` at.
    fn moved(id: &str, stopped: Option<usize>) -> Value {
        played(id, stopped).1.expect("the play moves something")
    }

    /// How a story's play went, and its motion ([`moved`]).
    fn played(id: &str, stopped: Option<usize>) -> (Option<plays::Played>, Option<Value>) {
        let data = Data::new();
        let text_system = gpui_kit::platform::current_platform(true).text_system();
        let tree =
            TestAppContext::build_with_text_system(TestDispatcher::new(0), None, text_system);
        tree.update(althar_kit::init);
        tree.update(gpui_kit::base::init);
        let viewport = size(px(900.), px(900.));
        let story = stories::select(&data, &[id.into()]).unwrap().remove(0);
        let now = data.area(&story.area).unwrap().now.parse().unwrap();
        althar_kit::clock::fix(now, jiff::tz::TimeZone::UTC);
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
        let (played, _) =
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
            .update_window(window, |_, window, cx| crate::capture::close(window, cx))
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
            stopped,
        )
        .unwrap();
        tree.quit();
        (played, motion)
    }

    /// Plays that stopped short once run to their end: a clock that runs (`startsAt`), a choice pressed on its way
    /// into its panel, words GPUI set apart in a menu, an SVG's `<title>`, and focus on the parent of what was said.
    #[test]
    fn a_play_runs_to_its_end() {
        for id in [
            "coordinator-tasklaunch--kept-by-the-runtime",
            "setup-controlcenter--in-other-apps",
            "chrome-projectheader--made-of",
            "setup-phones-pairphone--waiting",
            "coordinator-taskask--asks-to-stop",
        ] {
            let played = played(id, None).0.expect("it has a play");
            assert!(played.failed.is_none(), "{id}: {:?}", played.failed);
            assert_eq!(played.done, played.steps, "{id}");
        }
    }

    /// A countdown's last second starts what it counts to, its bar still there: nothing moves, and it is never drawn
    /// empty.
    #[test]
    fn a_countdown_ends_at_its_last_second() {
        let motion = played("coordinator-tasklaunch--starts-on-its-own", None).1;
        assert!(motion.is_none(), "it moved: {motion:?}");
    }

    /// A story whose play runs past the last of the first samples (1 s) and leaves it still has its nodes in
    /// `motion.json`: the samples after the play read the tree as the play left it, not one that has published
    /// nothing, which would write none of them and say the tree differs.
    #[test]
    fn a_play_that_ends_settled_after_a_second_still_writes_its_nodes() {
        let motion = moved("primitives-branchselect--finding", None);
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

    fn last_sample(motion: &Value) -> u64 {
        motion["samples"].as_array().unwrap().last().unwrap()["t"]
            .as_u64()
            .unwrap()
    }

    /// The window ends where a sample since the play ended shows it still: a turn that starts working 2.2 s in, which
    /// the play waits for, is sampled after it, though the two samples before it were the same.
    #[test]
    fn what_the_last_step_of_a_play_brings_is_sampled() {
        assert_eq!(
            last_sample(&moved("thread-task-thread--live-turn", None)),
            3000
        );
    }

    /// A play that stopped at a step is played up to it, as the web's is, and not on into the second it would wait
    /// there.
    #[test]
    fn a_play_that_stopped_is_played_up_to_the_step_it_stopped_at() {
        assert_eq!(
            last_sample(&moved("setup-controlcenter--at-rest", Some(3))),
            1000
        );
    }
}
