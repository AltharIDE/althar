//! What moves in the window as it is used, for the specs to hold to what moves in Electron's (apps/desktop/e2e/driver/moved.ts):
//! each part the kit says it moves, by the class it goes by, what of it changed, from when to when. It is read from what the
//! kit records of each frame ([`observe`]), as the gallery's motion capture reads a story, and draws each frame whole
//! while it is on.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

use althar_kit::observe::{self, Moves};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, App, AsyncApp, Window};
use serde_json::{Value, json};

/// How long a part has been still for it to have ended.
const STILL: Duration = Duration::from_millis(130);

#[derive(Clone, Copy, PartialEq)]
struct Row {
    at: [f32; 4],
    opacity: f32,
    moves: Option<Moves>,
    looped: bool,
    ink: u64,
}

struct Kept {
    what: String,
    said: String,
    row: Row,
    seen: Instant,
    /// What of it changed, and when that began and was last seen.
    props: BTreeSet<&'static str>,
    began: Option<Instant>,
    last: Instant,
    /// It came since last asked, at this opacity; or went, at that one.
    came: Option<f32>,
}

#[derive(Default)]
struct Watch {
    asked: Option<Instant>,
    kept: HashMap<u64, Kept>,
    gone: Vec<Value>,
    frames: u32,
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

fn hashed(of: impl std::hash::Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher as _};
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

fn rows(window: &Window) -> Vec<(u64, String, String, Row)> {
    let nodes = observe::nodes(window);
    let parts = observe::parts(window);
    let classes: HashMap<u64, String> = (observe::dom(window).iter())
        .filter_map(|one| {
            let classes: Vec<&str> = one.classes.iter().map(|class| class.as_ref()).collect();
            Some((one.node?, classes.join(".")))
        })
        .collect();
    let row = |bounds: gpui_kit::Bounds<gpui_kit::Pixels>, opacity, moves, looped, ink| Row {
        at: [
            bounds.left().into(),
            bounds.top().into(),
            bounds.size.width.into(),
            bounds.size.height.into(),
        ],
        opacity,
        moves,
        looped,
        ink,
    };
    let inks = |colours: &Option<_>| hashed(format!("{colours:?}"));
    let mut found = Vec::new();
    for node in &nodes {
        let role = super::role_name(node.node.role());
        let class = classes.get(&node.id).filter(|class| !class.is_empty());
        let label = node.node.label().unwrap_or_default();
        let said = node.said.as_ref();
        found.push((
            node.id,
            (said.and_then(|said| said.part).map(str::to_owned))
                .or(class.cloned())
                .unwrap_or_else(|| role.to_string()),
            format!("{role} {}", label.chars().take(40).collect::<String>()),
            row(
                node.bounds,
                node.opacity,
                said.and_then(|said| said.moves),
                false,
                inks(&said.map(|said| (said.background, said.color))),
            ),
        ));
    }
    let mut keys: Vec<u64> = Vec::new();
    let mut counts: HashMap<u64, usize> = HashMap::new();
    for part in &parts {
        let above = match part.above {
            Some(observe::Above::Node(at)) => nodes.get(at).map_or(0, |node| node.id),
            Some(observe::Above::Part(at)) => keys.get(at).copied().unwrap_or(0),
            None => 0,
        };
        let own = match part.kept {
            Some(kept) => hashed((above, kept)),
            None => {
                let own = hashed((above, part.place, part.name, part.own));
                let nth = counts.entry(own).or_default();
                *nth += 1;
                hashed((own, *nth))
            }
        };
        keys.push(own);
        let within = match part.above {
            Some(observe::Above::Node(at)) => (nodes.get(at))
                .and_then(|node| node.node.label())
                .unwrap_or_default()
                .to_owned(),
            _ => String::new(),
        };
        if part.painted {
            found.push((
                own,
                part.name.to_owned(),
                format!("in {}", within.chars().take(40).collect::<String>()),
                row(
                    part.bounds,
                    part.opacity,
                    part.moves,
                    part.looped.is_some(),
                    inks(&part.colours),
                ),
            ));
        }
    }
    found
}

/// What of a part changed from one frame to the next.
fn changed(was: &Row, now: &Row) -> Vec<&'static str> {
    let mut props = Vec::new();
    let near = |one: f32, two: f32| (one - two).abs() < 0.004;
    if !near(was.opacity, now.opacity) {
        props.push("opacity");
    }
    if let (Some(one), Some(two)) = (was.moves, now.moves) {
        if !near(one.scale, two.scale) {
            props.push("scale");
        }
        if (one.shift.iter().zip(&two.shift)).any(|(one, two)| !near(*one, *two)) {
            props.push("translate");
        }
        if !near(one.turns, two.turns) {
            props.push("rotate");
        }
        if two.ran && two.inks && was.ink != now.ink {
            props.push("color");
        }
        if (two.ran || two.sized) && (0..2).any(|at| (was.at[at + 2] - now.at[at + 2]).abs() > 0.3)
        {
            props.push("size");
        }
        if two.slides && (0..2).any(|at| (was.at[at] - now.at[at]).abs() > 0.3) {
            props.push("slides");
        }
    }
    props
}

fn told(kept: &Kept, asked: Instant, gone: Option<f32>) -> Option<Value> {
    if kept.props.is_empty() && kept.came.is_none() && gone.is_none() {
        return None;
    }
    let since = |at: Instant| at.saturating_duration_since(asked).as_millis() as u64;
    let began = kept.began.unwrap_or(kept.last);
    Some(json!({
        "what": kept.what,
        "said": kept.said,
        "props": kept.props,
        "from": since(began),
        "ms": if kept.row.looped { -1 } else { kept.last.saturating_duration_since(began).as_millis() as i64 },
        "came": kept.came,
        "gone": gone,
    }))
}

/// Draws a frame whole and reads it, each time one begins, for as long as it is asked.
fn follow(window: &mut Window, cx: &mut App) {
    observe::record(true);
    observe::begin_frame(window);
    window.render_frame(cx);
    let now = Instant::now();
    let rows = rows(window);
    observe::begin_frame(window);
    observe::record(false);
    WATCH.with_borrow_mut(|watch| {
        let Some(watch) = watch else { return };
        watch.frames += 1;
        let asked = *watch.asked.get_or_insert(now);
        if rows.is_empty() {
            return;
        }
        let first = watch.frames < 3;
        for (key, what, said, row) in rows {
            match watch.kept.get_mut(&key) {
                Some(kept) => {
                    if !row.looped {
                        let props = changed(&kept.row, &row);
                        if !props.is_empty() {
                            // It began as the frame before was drawn.
                            kept.began.get_or_insert(kept.seen);
                            kept.last = now;
                            kept.props.extend(props);
                        }
                    }
                    (kept.row, kept.seen) = (row, now);
                }
                None => {
                    watch.kept.insert(
                        key,
                        Kept {
                            what,
                            said,
                            row,
                            seen: now,
                            props: BTreeSet::new(),
                            began: None,
                            last: now,
                            came: (!first).then_some(row.opacity),
                        },
                    );
                }
            }
        }
        // What this frame has not is gone.
        let gone: Vec<u64> = (watch.kept.iter())
            .filter(|(_, kept)| kept.seen != now)
            .map(|(key, _)| *key)
            .collect();
        for key in gone {
            if let Some(kept) = watch.kept.remove(&key) {
                watch
                    .gone
                    .extend(told(&kept, asked, Some(kept.row.opacity)));
            }
        }
    });
    observe::on_endless_frame(window, |window, cx| {
        if WATCH.with_borrow(Option::is_some) {
            follow(window, cx);
        }
    });
}

/// `moved <ms>`: what moved since last asked; the first begins it.
pub async fn moved(
    window: AnyWindowHandle,
    most: &str,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let most = Duration::from_millis(most.parse().map_err(|_| "moved takes a time".to_owned())?);
    let started = WATCH.with_borrow_mut(|watch| {
        let first = watch.is_none();
        watch.get_or_insert_default();
        first
    });
    if started {
        cx.update(|cx| window.update(cx, |_, window, cx| follow(window, cx)))
            .map_err(|_| "the window has closed".to_owned())?;
        return Ok(json!({ "moved": [] }));
    }
    let until = Instant::now() + most;
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(60))
            .await;
        let resting = WATCH.with_borrow(|watch| {
            watch.as_ref().is_none_or(|watch| {
                watch
                    .kept
                    .values()
                    .all(|kept| kept.began.is_none() || kept.last.elapsed() > STILL)
            })
        });
        if Instant::now() > until
            || (resting && Instant::now() + most > until + Duration::from_millis(150))
        {
            break;
        }
    }
    Ok(WATCH.with_borrow_mut(|watch| {
        let Some(watch) = watch else {
            return json!({ "moved": [] });
        };
        let asked = watch.asked.unwrap_or_else(Instant::now);
        let mut said: Vec<Value> = std::mem::take(&mut watch.gone);
        for kept in watch.kept.values_mut() {
            said.extend(told(kept, asked, None));
            (kept.props, kept.began, kept.came) = (BTreeSet::new(), None, None);
        }
        let frames = std::mem::take(&mut watch.frames).max(3);
        watch.frames = 3;
        watch.asked = Some(Instant::now());
        json!({ "moved": said, "frames": frames })
    }))
}
