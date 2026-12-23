//! Plays: each story's script (`data/plays/<area>.json`, which `bun run plays` writes from its play) run as
//! `data/README.md`'s "Running a script" says, and as the web's runner runs it (`conformance/web/plays.ts`), so a
//! case is captured where the play leaves the story.
//!
//! The play runs in the capture's test app, where the accessibility tree it finds its targets in is built
//! ([`play`]); each thing it does to the window is kept on a tape, which the headless app's window takes after
//! ([`replay`]), so both draw the story where the play left it. A story with no play has focus put down all the same,
//! as the preview's `afterEach` does after every story.

mod actions;
mod checks;
mod driver;
mod host;
mod keys;
mod page;
mod script;
pub(crate) mod selectors;
mod targets;
mod values;
mod work;

#[cfg(test)]
mod tests;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::Path,
    rc::Rc,
};

use anyhow::{Context as _, Result, bail};
use gpui_kit::{AnyWindowHandle, Bounds, HeadlessAppContext, Pixels, Size, TestAppContext};
use serde::Serialize;
use serde_json::Value;

use host::Headless;
pub use host::{Done, Host, Op, Published, Tree, deafness};

use crate::{data::Story, tree::Drawing};
use driver::Driver;
use script::Script;

/// How a story's play went, as `case.json`'s `play` records it.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Played {
    /// How many steps its script has, and how many ran to their end.
    pub steps: usize,
    pub done: usize,
    /// The step it stopped at, and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<Failed>,
    /// `called` steps of a mock the gallery can't read (the stories file's own, which nothing it draws stands for), or
    /// can't tell from another the args have under the same key.
    pub unread: usize,
    /// `called` steps read, which held.
    pub calls: usize,
    /// Presses a person couldn't make where the play made them (outside the viewport).
    pub synthetic: usize,
    /// Whether the script isn't the whole play: some of its steps the translator couldn't say.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unported: bool,
    /// Where the pixels' window went another way than the tree's while it took the tape.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diverged: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Failed {
    /// Its place among the script's top-level steps, from 0.
    pub step: usize,
    pub why: String,
}

thread_local! {
    /// Each area's plays, by story, as read once.
    static PLAYS: RefCell<HashMap<String, Rc<HashMap<String, Value>>>> = RefCell::new(HashMap::new());
}

/// A story's script, where it has a play.
/// Whether a story's play asks how focus shows (`:focus-visible`). On the web user-event's answer stops such a play,
/// which is then played again as a person makes it, so it is played so here from the start.
pub fn asks_how_focus_shows(story: &Story) -> Result<bool> {
    let plays = plays_of(story)?;
    Ok((plays.get(&story.id)).is_some_and(|play| play.to_string().contains(":focus-visible")))
}

fn script_of(story: &Story) -> Result<Option<Script>> {
    plays_of(story)?
        .get(&story.id)
        .map(|play| Script::read(play).with_context(|| format!("{}'s script", story.id)))
        .transpose()
}

/// The plays of a story's area, by story.
fn plays_of(story: &Story) -> Result<Rc<HashMap<String, Value>>> {
    let plays = PLAYS.with(|plays| plays.borrow().get(&*story.area).cloned());
    Ok(match plays {
        Some(plays) => plays,
        None => {
            let read = Rc::new(read_area(&story.area)?);
            PLAYS.with(|plays| {
                plays
                    .borrow_mut()
                    .insert(story.area.to_string(), read.clone())
            });
            read
        }
    })
}

fn read_area(area: &str) -> Result<HashMap<String, Value>> {
    let path =
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/data/plays")).join(format!("{area}.json"));
    if !path.exists() {
        return Ok(HashMap::new());
    }
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let mut file: Value =
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    if file["format"].as_f64() != Some(1.) {
        bail!(
            "{}: a plays file of format 1, which `bun run plays` writes",
            path.display()
        );
    }
    match file["plays"].take() {
        Value::Object(plays) => Ok(plays.into_iter().collect()),
        _ => bail!("{}: its plays are an object, by story", path.display()),
    }
}

/// Runs the story's play in the tree's window, settled as it is: how it went, where the story has one, and the tape
/// for the pixels' window. A story with no play just has focus put down.
pub fn play(
    story: &Story,
    drawing: &Drawing,
    root: Rc<Cell<Option<Bounds<Pixels>>>>,
    cx: &TestAppContext,
    window: AnyWindowHandle,
    viewport: Size<Pixels>,
) -> Result<(Option<Played>, Vec<Op>)> {
    let viewport = Bounds::new(Default::default(), viewport);
    let driver = Driver::new(Tree::new(cx, window), drawing, root, viewport)
        .read_at(crate::capture::held(&story.id));
    match script_of(story)? {
        Some(script) => {
            let (mut played, tape) = driver.play(&script)?;
            played.unported = script.unported;
            Ok((Some(played), tape))
        }
        None => Ok((None, driver.rest()?)),
    }
}

/// As [`play`], in a host of the caller's: the motion capture's, which samples the window as the play goes, up to the
/// step it `stopped` at when it was first played. How it went, where the story has one.
pub fn play_in<H: Host>(
    story: &Story,
    drawing: &Drawing,
    root: Rc<Cell<Option<Bounds<Pixels>>>>,
    host: H,
    viewport: Size<Pixels>,
    stopped: Option<usize>,
) -> Result<Option<Played>> {
    let viewport = Bounds::new(Default::default(), viewport);
    let driver =
        Driver::new(host, drawing, root, viewport).read_at(crate::capture::held(&story.id));
    Ok(match script_of(story)? {
        Some(mut script) => {
            script.steps.truncate(stopped.unwrap_or(usize::MAX));
            Some(driver.play(&script)?.0)
        }
        // With none, Storybook lets it complete all the same, and puts focus down.
        None => {
            driver.finish()?;
            None
        }
    })
}

/// Whether the story has a play: its motion is then the play's, from the story's first frame.
pub fn has_play(story: &Story) -> Result<bool> {
    Ok(script_of(story)?.is_some())
}

/// The tape the play left taken in the pixels' window; where it went another way, where.
pub fn replay(
    tape: &[Op],
    cx: &mut HeadlessAppContext,
    window: AnyWindowHandle,
) -> Result<Option<String>> {
    host::replay(tape, &mut Headless::new(cx, window))
}
