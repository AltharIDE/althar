//! A script run as `data/README.md`'s "Running a script" says, as the web runner (`conformance/web/plays.ts`) runs
//! it: the steps in order, stopping at the first that fails; a frame and a task after each action; a target looked
//! for, and a check given, up to 1000 ms on the gallery's stepped clock; inside a `waitFor`, each tried once and the
//! `waitFor` trying again every 50 ms and whenever the page changes. After the last step, what the preview's `afterEach` does ([`Driver::finish`]).

use std::{cell::Cell, collections::HashMap, rc::Rc, time::Duration};

use anyhow::{Result, anyhow};
use gpui_kit::{Bounds, Modifiers, Pixels, Point, point, px};

use super::{
    Failed, Played,
    checks::Told,
    host::{Host, Op, Recording},
    page::Page,
    script::{Asked, Kind, Script, Step, Target},
    targets::{self, Element, Found, Refs},
    work::Names,
};
use crate::tree::Drawing;

/// How long a target a step needs is looked for, and a check given to hold.
pub const PATIENCE: Duration = Duration::from_millis(1000);
/// How long a story has been up as its play starts on the web: a `waitFor` that ends on what its timers bring sees as much
/// more of them.
const UP: Duration = Duration::from_millis(100);
/// How often a `waitFor`, a check or a target is tried again: Testing Library's interval.
pub const INTERVAL: Duration = Duration::from_millis(50);
/// How long Storybook waits after a story's play (or its first render) before it looks whether animations still
/// run, and then, with none running, calls `afterEach` and says the story is rendered (`waitForAnimations`).
pub const COMPLETING: Duration = Duration::from_millis(100);
/// How long after an overlay is drawn shut what began with its exit has ended too: four frames.
const WITH_IT: Duration = Duration::from_millis(67);
/// How long after the play it waits for them at most, one that goes on for ever by a component's own hand among them
/// (the light's drift).
const COMPLETED: Duration = Duration::from_millis(5000);

/// Why a run stopped: the play failed at a step, or the capture itself broke.
pub enum Stop {
    Play(String),
    Capture(anyhow::Error),
}

impl From<anyhow::Error> for Stop {
    fn from(error: anyhow::Error) -> Stop {
        Stop::Capture(error)
    }
}

impl Stop {
    /// Where nothing is left of the play to fail, a stop is the capture's error.
    fn error(self) -> anyhow::Error {
        match self {
            Stop::Play(why) => anyhow!(why),
            Stop::Capture(error) => error,
        }
    }
}

pub type Run<T> = std::result::Result<T, Stop>;

/// A play's failure: why.
pub fn fails<T>(why: impl Into<String>) -> Run<T> {
    Err(Stop::Play(why.into()))
}

pub struct Driver<'a, H: Host> {
    pub(super) window: Recording<H>,
    page: Option<Page>,
    pub(super) refs: Refs,
    pub(super) boxes: HashMap<String, Bounds<Pixels>>,
    pub(super) numbers: HashMap<String, f64>,
    /// What the play's own names stand for, where only the page could say (`let`, `loop`).
    pub(super) names: Names,
    pub(super) drawing: &'a Drawing,
    /// How many calls of each mock were forgotten (`clearCalls`).
    pub(super) cleared: HashMap<String, usize>,
    root: Rc<Cell<Option<Bounds<Pixels>>>>,
    viewport: Bounds<Pixels>,
    /// How long the play has run, on the clock it steps.
    pub(super) elapsed: Duration,
    /// Whether the play has done anything yet, or waited.
    pub(super) begun: bool,
    /// When a story that never settles is read: its play is done by then, whatever still draws itself.
    read_at: Option<Duration>,
    pub(super) modifiers: Modifiers,
    /// Keys held down (`{ArrowDown>}`), not modifiers, until let go or the play's end.
    pub(super) held: Vec<String>,
    /// Whether the pointer has moved onto the page: it is taken off it at the end.
    pub(super) moved: bool,
    /// Where it is, and whether its button is down.
    pub(super) pointer: Point<Pixels>,
    pub(super) pressing: bool,
    /// Whether files are being dragged over the window.
    pub(super) dragging: bool,
    /// How far a scroller has been scrolled by the play, by the part scrolled.
    pub(super) scrolled: HashMap<u64, (f32, f32)>,
    /// How long a target a step needs is looked for: none inside a `waitFor`, which tries again itself.
    patience: Duration,
    pub(super) played: Played,
}

impl<'a, H: Host> Driver<'a, H> {
    pub fn new(
        host: H,
        drawing: &'a Drawing,
        root: Rc<Cell<Option<Bounds<Pixels>>>>,
        viewport: Bounds<Pixels>,
    ) -> Driver<'a, H> {
        Driver {
            window: Recording::new(host),
            page: None,
            refs: Refs::default(),
            boxes: HashMap::new(),
            numbers: HashMap::new(),
            names: Names::default(),
            drawing,
            cleared: HashMap::new(),
            root,
            viewport,
            elapsed: Duration::ZERO,
            begun: false,
            read_at: None,
            modifiers: Modifiers::default(),
            held: Vec::new(),
            moved: false,
            pointer: Point::default(),
            pressing: false,
            dragging: false,
            scrolled: HashMap::new(),
            patience: PATIENCE,
            played: Played::default(),
        }
    }

    /// The story is read `at` after its first frame, if it never settles.
    pub fn read_at(self, at: Option<Duration>) -> Self {
        Driver {
            read_at: at,
            ..self
        }
    }

    /// Runs the script to its end or its first failure, then what `afterEach` does; how it went, and the tape.
    pub fn play(mut self, script: &Script) -> Result<(Played, Vec<Op>)> {
        self.played.steps = script.steps.len();
        self.frame().map_err(Stop::error)?;
        for (at, step) in script.steps.iter().enumerate() {
            match self.step(step, true) {
                Ok(()) => self.played.done += 1,
                Err(Stop::Play(why)) => {
                    self.played.failed = Some(Failed { step: at, why });
                    break;
                }
                Err(Stop::Capture(error)) => return Err(error),
            }
        }
        self.finish()
    }

    /// What the preview's `afterEach` does where the story has no play to run: focus put down.
    pub fn rest(mut self) -> Result<Vec<Op>> {
        self.op(Op::Blur).map_err(Stop::error)?;
        self.op(Op::Park).map_err(Stop::error)?;
        Ok(self.window.tape)
    }

    /// After the last step: keys let go; the pointer taken off the page, deaf, where it moved (user-event's leaves no
    /// `:hover`, while what the page made of its moves stays); the story let complete, as Storybook lets it before
    /// its `afterEach` (100 ms, then animations let finish); focus put down.
    pub fn finish(mut self) -> Result<(Played, Vec<Op>)> {
        let run = (|| -> Run<()> {
            self.let_go()?;
            // Where nothing shows the pointer over it already, it stays: the clock runs on after the play, and GPUI
            // finds, as it next paints, that it has left what pointing at opened.
            if self.moved && !althar_kit::control::unfelt() {
                self.op(Op::Deaf(true))?;
                self.pointer_to(point(px(-1.), px(-1.)))?;
                self.after_action()?;
                self.op(Op::Deaf(false))?;
            }
            // Storybook lets a story complete before `afterEach` (its `completing` phase): 100 ms pass, then every
            // finite animation still running finishes.
            let until = self.elapsed + COMPLETED;
            self.advance(COMPLETING)?;
            // Storybook puts focus down the moment the last animation it waited for finishes, before that
            // animation's own end is heard: focus an exit gives back as it ends (a popover's, to its trigger) is
            // given after, and stays. So where focus moved as the last animation finished, it isn't put down.
            // What it goes to may start more of its own (a button's tooltip), which nothing waits for either.
            let mut held = self.page()?.focus;
            // When an overlay was drawn shut while something else still moved, which is waited for, and whether the overlay
            // has given focus back since. What began with its exit ends with it on the web, its focus given back after
            // both; here it may be a frame or two behind, and what focus came to starts more of its own. What goes on for
            // longer than that is what Storybook waits for, and focus is put down after it, wherever it went.
            let mut shut_at = None;
            let mut given = false;
            // Where what was there as the overlay was drawn shut stood then, and when any of it last moved: what the focus
            // brings, as a tooltip or its button's own colours, isn't waited for.
            let mut stood = HashMap::new();
            let mut moved_at = None;
            let given_back = loop {
                // Drawn once for where everything is now, and again for what still asks to go on from there: what has
                // just ended is done with at its last frame, and what follows shows at the next.
                althar_kit::motion::take_shut();
                self.frame()?;
                let shut = althar_kit::motion::take_shut();
                let animations = self.op(Op::Frame)?.animations;
                if shut > 0 && animations == shut {
                    // An overlay's exit was the last: focus is put down as it is drawn shut, and what then hears it has
                    // ended gives focus back or doesn't, as it finds it.
                    self.op(Op::Blur)?;
                    self.op(Op::Tick(self.next_frame()))?;
                    self.frame()?;
                    self.frame()?;
                    break true;
                }
                if shut > 0 {
                    shut_at = Some(self.elapsed);
                    stood = self.boxes()?;
                } else if given {
                    let now = self.boxes()?;
                    for (id, was) in &mut stood {
                        if let Some(at) = now.get(id).filter(|at| *at != was) {
                            (*was, moved_at) = (*at, Some(self.elapsed));
                        }
                    }
                    if shut_at.is_some_and(|at| {
                        self.elapsed > at + WITH_IT
                            && moved_at.is_none_or(|moved| moved <= at + WITH_IT)
                    }) {
                        break true;
                    }
                }
                let now = self.page()?.focus;
                if shut_at.is_some() && now != held {
                    (held, given) = (now, now.is_some());
                }
                if now.is_some() && now != held {
                    // The last one only where nothing it waited for goes on: a menu gives focus back as it goes, while
                    // the rows its choice moved still slide.
                    let before = self.boxes()?;
                    self.op(Op::Tick(self.next_frame()))?;
                    self.frame()?;
                    let after = self.boxes()?;
                    if !(after.iter()).any(|(id, at)| before.get(id).is_some_and(|was| was != at)) {
                        break true;
                    }
                    held = now;
                    continue;
                }
                let next = self.elapsed + self.next_frame();
                let read = self.read_at.is_some_and(|at| next > at);
                if animations == 0 || self.elapsed >= until || read {
                    break given && shut_at.is_some_and(|at| self.elapsed <= at + WITH_IT);
                }
                self.op(Op::Tick(self.next_frame()))?;
            };
            if !given_back {
                self.op(Op::Blur)?;
            }
            self.op(Op::Park)?;
            Ok(())
        })();
        match run {
            Ok(()) | Err(Stop::Play(_)) => Ok((self.played, self.window.tape)),
            Err(Stop::Capture(error)) => Err(error),
        }
    }

    /// How long until the next frame: the window's own, but for a story read on the held clock, whose frames are that clock's.
    fn next_frame(&self) -> Duration {
        if self.read_at.is_none() {
            return self.window.next_frame();
        }
        let next = (1..)
            .map(crate::motion::frame_time)
            .find(|at| *at > self.elapsed);
        next.map_or_else(|| self.window.next_frame(), |at| at - self.elapsed)
    }

    /// Where each node is drawn now, and each part named for what moves it (a waveform's bars), by its name and its order.
    fn boxes(&mut self) -> Run<HashMap<(&'static str, u64), Bounds<Pixels>>> {
        let nodes = &self.page()?.nodes;
        let mut boxes: HashMap<_, _> = nodes
            .iter()
            .map(|node| (("", node.id), node.bounds))
            .collect();
        let mut count: HashMap<&'static str, u64> = HashMap::new();
        for part in &self.window.published().parts {
            let nth = count.entry(part.name).or_default();
            *nth += 1;
            boxes.insert((part.name, *nth), part.bounds);
        }
        Ok(boxes)
    }

    fn step(&mut self, step: &Step, patient: bool) -> Run<()> {
        let said_with = |stop: Stop| match stop {
            Stop::Play(why) => Stop::Play(format!("{}: {why}", said(step))),
            capture => capture,
        };
        match &step.kind {
            Kind::Find {
                target,
                keep,
                optional,
            } => {
                let found = self.find(target, *optional).map_err(said_with)?;
                if let Some(name) = keep {
                    self.refs.keep(name, found);
                }
            }
            Kind::Do(action) => {
                self.act(action).map_err(said_with)?;
                self.after_action()?;
            }
            Kind::Assert(check) => {
                let why = self.holds(patient, |driver| driver.check(check))?;
                if let Some(why) = why {
                    return Err(said_with(Stop::Play(why)));
                }
            }
            Kind::Called(called) => {
                let mut read = false;
                let why = self.holds(patient, |driver| {
                    Ok(match driver.called(called)? {
                        Told::Fails(why) => Some(why),
                        Told::Holds => {
                            read = true;
                            None
                        }
                        Told::Unread => {
                            read = false;
                            None
                        }
                    })
                })?;
                match why {
                    Some(why) => return Err(said_with(Stop::Play(why))),
                    None if read => self.played.calls += 1,
                    None => self.played.unread += 1,
                }
            }
            Kind::WaitFor { steps, timeout } => {
                let until = self.elapsed + *timeout + UP;
                loop {
                    let outer = std::mem::replace(&mut self.patience, Duration::ZERO);
                    let tried = steps.iter().try_for_each(|inner| self.step(inner, false));
                    self.patience = outer;
                    match tried {
                        Ok(()) => break,
                        Err(Stop::Play(why)) if self.elapsed >= until => return fails(why),
                        Err(Stop::Play(_)) => self.wait_for_change(false)?,
                        Err(capture) => return Err(capture),
                    }
                }
            }
            Kind::Group(steps) => {
                for inner in steps {
                    self.step(inner, true)?;
                }
            }
            Kind::If {
                asked,
                then,
                otherwise,
            } => {
                let holds = match asked {
                    Asked::Check(check) => self.check(check)?,
                    Asked::Expect(said) => self.expects(said)?,
                }
                .is_none();
                for inner in if holds { then } else { otherwise } {
                    self.step(inner, true)?;
                }
            }
            Kind::Each {
                target,
                keep,
                steps,
            } => {
                let mut all = target.clone();
                all.all = true;
                let list = match self.find(&all, false).map_err(said_with)? {
                    Found::Many(list) => list,
                    Found::One(one) => one.into_iter().collect(),
                };
                for element in list {
                    self.refs.keep(keep, Found::One(Some(element)));
                    for inner in steps {
                        self.step(inner, true)?;
                    }
                }
            }
            Kind::Let { name, said } => {
                let names = self.names.clone();
                let value = self.work(said, &names).map_err(said_with)?;
                self.names.set(name, value);
            }
            Kind::Expect(said) => {
                if let Some(why) = self.holds(patient, |driver| driver.expects(said))? {
                    return Err(said_with(Stop::Play(why)));
                }
            }
            Kind::Loop { name, of, steps } => {
                let names = self.names.clone();
                let each = self.work(of, &names).and_then(super::work::Val::list);
                for one in each.map_err(said_with)? {
                    self.names.set(name, one);
                    for inner in steps {
                        self.step(inner, true)?;
                    }
                }
            }
            Kind::Measure { measure, keep } => self.keep_measure(measure, keep)?,
            Kind::Known { said, holds } => {
                if !holds {
                    return fails(format!("the play's own check fails: {said}"));
                }
            }
            Kind::Fail(said) => return fails(format!("the play fails: {said}")),
            Kind::Unported { source, why } => {
                return fails(format!(
                    "a step the translator couldn't say ({why}): {source}"
                ));
            }
        }
        Ok(())
    }

    /// A check given up to a second to hold, tried again every 50 ms and whenever the page changes, where the step is patient; else tried once.
    /// `None` where it holds, else why not.
    fn holds(
        &mut self,
        patient: bool,
        mut ask: impl FnMut(&mut Self) -> Run<Option<String>>,
    ) -> Run<Option<String>> {
        let until = self.elapsed + PATIENCE;
        loop {
            let why = ask(self)?;
            if why.is_none() || !patient || self.elapsed >= until {
                return Ok(why);
            }
            self.wait_for_change(false)?;
        }
    }

    /// What a target finds, looked for as long as it may take to come (`findBy…`, or any target a step needs), on
    /// every frame; then as it is, where it still isn't.
    pub(super) fn find(&mut self, target: &Target, optional: bool) -> Run<Found> {
        let wait = target.wait.unwrap_or_default().max(if optional {
            Duration::ZERO
        } else {
            self.patience
        });
        let until = self.elapsed + wait;
        loop {
            let found = self.query(target, false)?;
            let there = match &found {
                Ok(Found::One(one)) => one.is_some(),
                Ok(Found::Many(list)) => !list.is_empty(),
                Err(_) => false,
            };
            if there {
                return found.map_err(Stop::Play);
            }
            if self.elapsed >= until {
                return self.query(target, optional)?.map_err(Stop::Play);
            }
            self.wait_for_change(true)?;
        }
    }

    pub(super) fn one(&mut self, target: &Target) -> Run<Element> {
        match self.find(target, false)? {
            Found::One(Some(element)) => Ok(element),
            Found::One(None) => fails("it isn't there"),
            Found::Many(_) => fails("a list, not one element"),
        }
    }

    pub(super) fn many(&mut self, target: &Target) -> Run<Vec<Element>> {
        match self.find(target, false)? {
            Found::Many(list) => Ok(list),
            Found::One(_) => fails("one element, not a list"),
        }
    }

    /// What `target` finds now, once: as `targets::find`.
    pub(super) fn query(
        &mut self,
        target: &Target,
        optional: bool,
    ) -> Run<std::result::Result<Found, targets::Why>> {
        let given = match target.works() {
            true => {
                let names = self.names.clone();
                match self.given(target.clone(), &names) {
                    Ok(given) => Some(given),
                    Err(Stop::Play(why)) => return Ok(Err(why)),
                    Err(capture) => return Err(capture),
                }
            }
            false => None,
        };
        self.page()?;
        let page = self.page.as_ref().expect("read just now");
        Ok(targets::find(
            page,
            &self.refs,
            given.as_ref().unwrap_or(target),
            optional,
        ))
    }

    /// The page as the last frame drew it.
    pub(super) fn page(&mut self) -> Run<&Page> {
        if self.page.is_none() {
            let root = self.root.get().unwrap_or_default();
            self.page = Some(Page::read(self.window.published(), root, self.viewport)?);
        }
        Ok(self.page.as_ref().expect("read just now"))
    }

    pub(super) fn op(&mut self, op: Op) -> Run<super::host::Done> {
        if matches!(op, Op::Frame) {
            self.page = None;
        }
        self.begun |= !matches!(op, Op::Frame | Op::Park);
        if let Op::Tick(by) = op {
            self.elapsed += by;
        }
        Ok(self.window.apply(op)?)
    }

    /// The page as it is at this time, where it was drawn ahead of it ([`Host::draw_now`]).
    pub(super) fn draw_now(&mut self) -> Run<()> {
        self.page = None;
        Ok(self.window.draw_now()?)
    }

    /// A frame drawn, with what it published read: how many things asked for it.
    pub(super) fn frame(&mut self) -> Run<usize> {
        Ok(self.op(Op::Frame)?.asked)
    }

    /// The clock moved on by `by`, then a frame.
    pub(super) fn frame_after(&mut self, by: Duration) -> Run<usize> {
        self.op(Op::Tick(by))?;
        self.frame()
    }

    /// Time passing as a browser passes it, frame by frame.
    pub(super) fn advance(&mut self, by: Duration) -> Run<()> {
        let mut left = by;
        while !left.is_zero() {
            let step = left.min(self.next_frame());
            self.frame_after(step)?;
            left -= step;
        }
        Ok(())
    }

    /// The page's nodes, each by its id, its role and its name: what a change to it comes or goes among.
    pub(super) fn named(&self) -> Vec<(u64, gpui_kit::Role, Option<String>)> {
        let nodes = &self.window.published().nodes;
        let named = nodes.iter().map(|node| {
            (
                node.id,
                node.node.role(),
                node.node.label().map(str::to_owned),
            )
        });
        named.collect()
    }

    /// Time passing until a check is tried again: 50 ms on, or as soon as what the page shows changes, as Testing
    /// Library watches the page for it (a tip that opens 180 ms after it is pointed at is found then, and what a
    /// menu covered as soon as the menu is gone).
    fn wait_for_change(&mut self, finding: bool) -> Run<()> {
        let before = self.named();
        let mut left = INTERVAL;
        while !left.is_zero() {
            let mut step = left.min(self.next_frame());
            left -= step;
            while !step.is_zero() {
                // To each whole millisecond, which timers are set by.
                let past = Duration::from_nanos(u64::from(self.elapsed.subsec_nanos()) % 1_000_000);
                let by = step.min(Duration::from_millis(1) - past);
                step -= by;
                if self.op(Op::Tick(by))?.changed && !step.is_zero() {
                    // What opens is measured as it is first drawn, and stands where it is placed from the next.
                    self.frame()?;
                    self.frame()?;
                    return Ok(());
                }
            }
            althar_kit::motion::take_shut();
            self.frame()?;
            if finding && althar_kit::motion::take_shut() > 0 {
                // What a select's list covered is there as soon as its exit has ended, in the frame that ends it.
                althar_kit::motion::hearing_shut(|| self.frame())?;
            }
            if self.named() != before {
                return Ok(());
            }
        }
        Ok(())
    }

    /// What follows an action, as user-event waits after its own: what it set going done, and the page drawn again,
    /// with no time passing. user-event (`delay: 0`) waits on a task, not a frame, so the web runs a play's steps
    /// one after another at the same time on its clock until one waits; so does this.
    pub(super) fn after_action(&mut self) -> Run<()> {
        self.op(Op::Park)?;
        self.frame()?;
        self.op(Op::Park)?;
        Ok(())
    }
}

/// A step as the web runner says it in a failure: its JSON, cut short.
fn said(step: &Step) -> String {
    let said = step.said.to_string();
    match said.char_indices().nth(200) {
        Some((cut, _)) => format!("{}…", &said[..cut]),
        None => said,
    }
}
