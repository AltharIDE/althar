//! `setup/ProjectPulse`: the head of a project's General: its mark and its name, changed in place, and its pulse, half
//! a year of its merged work in its colour, a square a day and a column a week, the busiest day said under it until
//! another is pointed at; under them, its inks as a strip that turns under a notch ([`InkStrip`]). An ink pointed at
//! shows on the stage and the mark before it is chosen; after a roll the mark gives a small spring as it lands. Until
//! the pulse is read, or where it couldn't be, the squares are drawn empty and nothing is counted. Each change goes
//! out at once; the consumer shows it, and says when one didn't hold.
//!
//! What the engine doesn't draw, drawn here beside the tree: the stage's `radial-gradient` (a picture of the same
//! gradient under its content), the squares' `color-mix(in oklch, …)` (mixed in [`pulse::mix_oklch`] and given as the
//! square's own background), and the mark's `drop-shadow` filter; and the glide of `--pulse-stage` (`@property`), eased
//! here. The mark's `--pulse-mark` glide isn't: a new ink shows on it at once.

pub mod ink_strip;
pub mod pulse;

use std::{cell::Cell, collections::HashMap, rc::Rc};

use althar_kit::{
    ActiveTheme, clock,
    css::{El, Module, el},
    foundations::{ProjectInk, ProjectMark, picture::Picture},
    observe::ObservePart as _,
    primitives::{Field, FieldError, Form, Problem, ProblemSize, Provide},
};
use althar_tokens as tokens;
use althar_words::words;
use gpui_kit::{
    App, ElementId, Entity, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Subscription, Window,
    base::{Transition, transition},
    div,
};
use jiff::{Timestamp, civil::Date};
use serde::Deserialize;

pub use ink_strip::InkStrip;
use pulse::{
    PULSE_WEEKS, PulseDay, counted_from, day_name, day_of, mix_oklch, month_name, pulse_grid,
    since_name,
};

static STYLES: Module = Module::new("setup/ProjectPulse/ProjectPulse.module.css");

/// What a story's JSON gives it beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectPulseProps {
    pub name: SharedString,
    /// What its mark is drawn from: what stays when it is renamed, such as its id.
    pub seed: SharedString,
    pub ink: ProjectInk,
    /// The other projects' names, by the ink each has.
    pub taken: HashMap<ProjectInk, SharedString>,
    /// How many of its tasks merged each day they did, over the grid's weeks; `None` until read, or where it couldn't
    /// be.
    pub days: Option<Vec<PulseDay>>,
    /// When the project was made: the count starts there where that is within the grid.
    pub since: Option<Timestamp>,
    /// The day the grid ends on: today, unless given.
    pub today: Option<Timestamp>,
    /// The day pointed at to begin with, `YYYY-MM-DD`.
    pub default_pointed: Option<String>,
    /// Why the last change didn't hold.
    pub error: Option<SharedString>,
    /// The name given that didn't go through: it stays in the field, to send again.
    pub unsent: Option<SharedString>,
}

impl Default for ProjectPulseProps {
    fn default() -> ProjectPulseProps {
        ProjectPulseProps {
            name: SharedString::default(),
            seed: SharedString::default(),
            ink: ProjectInk::Teal,
            taken: HashMap::new(),
            days: None,
            since: None,
            today: None,
            default_pointed: None,
            error: None,
            unsent: None,
        }
    }
}

type Rename = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type Ink = Rc<dyn Fn(ProjectInk, &mut Window, &mut App)>;

/// The head of a project's General.
#[derive(IntoElement)]
pub struct ProjectPulse {
    id: ElementId,
    props: ProjectPulseProps,
    on_rename: Option<Rename>,
    on_ink: Option<Ink>,
    style: StyleRefinement,
}

impl ProjectPulse {
    pub fn new(id: impl Into<ElementId>, props: ProjectPulseProps) -> ProjectPulse {
        ProjectPulse {
            id: id.into(),
            props,
            on_rename: None,
            on_ink: None,
            style: StyleRefinement::default(),
        }
    }

    /// A new name, trimmed, and different from the one it has.
    pub fn on_rename(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectPulse {
        self.on_rename = Some(Rc::new(on));
        self
    }

    /// An ink chosen: at once, a roll's as it starts.
    pub fn on_ink(
        mut self,
        on: impl Fn(ProjectInk, &mut Window, &mut App) + 'static,
    ) -> ProjectPulse {
        self.on_ink = Some(Rc::new(on));
        self
    }
}

impl Styled for ProjectPulse {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What the head keeps between frames.
struct Pulse {
    /// What is typed, until it is kept or put back; `None` while the field shows the name.
    draft: Option<SharedString>,
    /// The name that didn't go through, as last given: one given anew is back in the field, unless another is typed.
    unsent: Option<SharedString>,
    /// What the field was last given.
    given: SharedString,
    problem: Option<&'static str>,
    /// Which field is drawn: a new one, with the name, replaces what was typed.
    reset: u32,
    /// The ink pointed at on the strip, and the one a roll set out from, held on the stage until it lands.
    pointed: Option<ProjectInk>,
    held: Option<ProjectInk>,
    landed: u32,
    day: Option<usize>,
    /// A square has heard the move the grid is hearing: the pointer is on a day, not in a gap.
    on_day: bool,
    /// Hearing the field's focus leave, while something is typed.
    heard: Option<Subscription>,
    refocus: Rc<Cell<bool>>,
}

/// Keeps what was typed: a new name goes out; one cleared stays to be fixed after Enter, and goes back when focus
/// leaves.
fn keep(
    pulse: &Entity<Pulse>,
    leaving: bool,
    name: &SharedString,
    on_rename: &Option<Rename>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(draft) = pulse.read(cx).draft.clone() else {
        return;
    };
    let trimmed = draft.trim();
    if trimmed.is_empty() {
        pulse.update(cx, |pulse, _| {
            if leaving {
                pulse.draft = None;
                pulse.problem = None;
                pulse.heard = None;
                pulse.reset += 1;
            } else {
                pulse.problem = Some(words().kit.setup.project_pulse.empty);
            }
        });
        window.refresh();
        return;
    }
    let trimmed = SharedString::from(trimmed.to_owned());
    pulse.update(cx, |pulse, _| {
        pulse.draft = None;
        pulse.problem = None;
        pulse.heard = None;
        pulse.reset += 1;
        pulse.refocus.set(!leaving);
    });
    if trimmed != *name
        && let Some(on_rename) = on_rename
    {
        on_rename(&trimmed, window, cx);
    }
    window.refresh();
}

/// A project colour as the theme has it, as `rgb()` bytes.
fn project_rgb(cx: &App, ink: ProjectInk) -> [f32; 3] {
    let theme = cx.theme().tokens;
    match theme.get(&format!("--project-{}", ink.as_str())) {
        Some(althar_tokens::Value::Colour(colour)) => [colour.r, colour.g, colour.b],
        _ => [0., 0., 0.],
    }
}

fn css_rgb([r, g, b]: [f32; 3]) -> String {
    format!(
        "rgb({},{},{})",
        (r * 255.).round(),
        (g * 255.).round(),
        (b * 255.).round()
    )
}

/// `--pulse-stage`: `shown`'s colour, eased to as the web's registered property is (`transition: --pulse-stage
/// var(--slow) var(--ease-out)`, a channel at a time), and at once with less motion.
fn glided(id: &ElementId, shown: [f32; 3], window: &mut Window, cx: &mut App) -> [f32; 3] {
    if cx.reduce_motion() {
        return shown;
    }
    ["r", "g", "b"]
        .into_iter()
        .zip(shown)
        .map(|(channel, to)| {
            let policy =
                Transition::new(tokens::SLOW).ease(|progress| tokens::EASE_OUT.sample(progress));
            transition((id.clone(), channel), to, policy, window, cx)
        })
        .collect::<Vec<_>>()
        .try_into()
        .unwrap_or(shown)
}

/// The stage's light: `radial-gradient(50% 90% at 10% 0%, <ink> 20%, transparent 70%)`.
fn light(ink: [f32; 3]) -> String {
    let [r, g, b] = ink.map(|channel| (channel * 255.).round());
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1" viewBox="0 0 1 1" preserveAspectRatio="none"><defs><radialGradient id="g" cx="0" cy="0" r="1" gradientTransform="translate(0.1 0) scale(0.5 0.9)"><stop offset="0" stop-color="rgb({r},{g},{b})" stop-opacity="0.2"/><stop offset="0.7" stop-color="rgb({r},{g},{b})" stop-opacity="0"/></radialGradient></defs><rect width="1" height="1" fill="url(#g)"/></svg>"#
    )
}

fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

fn date_of(at: Timestamp) -> Date {
    clock::zone().to_datetime(at).date()
}

impl RenderOnce for ProjectPulse {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let said = &words().kit.setup.project_pulse;
        let id = self.id.clone();
        let props = self.props;
        let today = props.today.map_or_else(|| date_of(clock::now()), date_of);
        let grid = pulse_grid(props.days.as_deref(), today);
        let first_day = props.default_pointed.as_ref().and_then(|pointed| {
            grid.cells
                .iter()
                .position(|cell| &day_of(cell.at) == pointed)
        });
        let pulse = window.use_keyed_state((id.clone(), "pulse"), cx, |_, _| Pulse {
            draft: None,
            unsent: None,
            given: props.name.clone(),
            problem: None,
            reset: 0,
            pointed: None,
            held: None,
            landed: 0,
            day: first_day,
            on_day: false,
            heard: None,
            refocus: Rc::new(Cell::new(false)),
        });
        pulse.update(cx, |pulse, _| {
            if pulse.unsent != props.unsent {
                pulse.unsent.clone_from(&props.unsent);
                if pulse.draft.is_none() && props.unsent.is_some() {
                    pulse.draft.clone_from(&props.unsent);
                    pulse.given = props.unsent.clone().unwrap_or_default();
                    pulse.reset += 1;
                }
            }
            if pulse.draft.is_none() {
                pulse.given.clone_from(&props.name);
            }
        });
        let (given, problem, reset, pointed, held, landed, day, refocus) = {
            let pulse = pulse.read(cx);
            (
                pulse.given.clone(),
                pulse.problem,
                pulse.reset,
                pulse.pointed,
                pulse.held,
                pulse.landed,
                pulse.day,
                pulse.refocus.clone(),
            )
        };
        let shown = pointed.or(held).unwrap_or(props.ink);
        let name = props.name.clone();

        // What is under the grid: the day pointed at, or the busiest.
        let says = match day.and_then(|day| grid.cells.get(day)) {
            Some(cell) if cell.merged.is_some() => {
                Some(said.day(&day_name(cell.at), f64::from(cell.merged.unwrap_or(0))))
            }
            _ => grid.busiest.and_then(|at| {
                let cell = &grid.cells[at];
                cell.merged
                    .map(|merged| said.busiest(&said.day(&day_name(cell.at), f64::from(merged))))
            }),
        };
        let count = grid.total.map(|total| {
            let from = counted_from(&grid, props.since.map(date_of), today);
            said.merged(f64::from(total), &since_name(from, today))
        });

        // One line throughout, as the web's `<input>` is: given the name again each time what was typed is kept or put
        // back, or the name changes while nothing is typed.
        let field_id = sub(&id, "name");
        let mut field = Field::new(field_id)
            .aria_label(said.name)
            .default_value(given.to_string())
            .given_again_on(format!("{reset}-{given}"))
            .invalid(problem.is_some())
            .focus_when(refocus)
            .on_change({
                let pulse = pulse.downgrade();
                let (name, on_rename) = (name.clone(), self.on_rename.clone());
                move |value, window, cx| {
                    let Some(pulse) = pulse.upgrade() else { return };
                    let value = value.clone();
                    pulse.update(cx, |pulse, _| {
                        pulse.draft = Some(value);
                        pulse.problem = None;
                    });
                    if pulse.read(cx).heard.is_none()
                        && let Some(line) = window.focused(cx)
                    {
                        let (leaving, name, on_rename) =
                            (pulse.downgrade(), name.clone(), on_rename.clone());
                        let heard = window.on_focus_out(&line, cx, move |_, window, cx| {
                            if let Some(pulse) = leaving.upgrade() {
                                keep(&pulse, true, &name, &on_rename, window, cx);
                            }
                        });
                        pulse.update(cx, |pulse, _| pulse.heard = Some(heard));
                    }
                    window.refresh();
                }
            });
        if pulse.read(cx).draft.is_some() {
            field = field.attr("data-own-escape", "");
        }
        if let Some(problem) = problem {
            field = field.description(problem);
        }

        // The squares: their level's colour, mixed in oklch as the module says.
        let theme = cx.theme().tokens;
        let ground = [theme.n_3.r, theme.n_3.g, theme.n_3.b];
        let ink = glided(&sub(&id, "stage-ink"), project_rgb(cx, shown), window, cx);
        let level_colour = |level: u8| -> Option<String> {
            let share = match level {
                1 => 0.32,
                2 => 0.56,
                3 => 0.80,
                _ => return None,
            };
            Some(css_rgb(mix_oklch(ink, share, ground)))
        };
        let cells = grid.cells.iter().enumerate().map(|(index, cell)| {
            let pulse = pulse.clone();
            let mut square = el(&STYLES, "")
                .tag("i")
                .attr("data-day", index.to_string())
                .attr("data-level", cell.level.to_string())
                .style("--week", (index / 7).to_string())
                // `calc(var(--week) * 8ms)`, which the engine doesn't multiply.
                .style("animation-delay", format!("{}ms", index / 7 * 8))
                .id(sub(&id, format!("day-{index}")))
                // Heard by the pointer's moves: the square follows it for its `:hover`, and GPUI keeps one hover
                // listener on an element.
                .on(div().id(sub(&id, format!("day-{index}"))).on_mouse_move(
                    move |_, window, cx| {
                        let changed = pulse.read(cx).day != Some(index);
                        pulse.update(cx, |pulse, _| {
                            pulse.day = Some(index);
                            pulse.on_day = true;
                        });
                        if changed {
                            window.refresh();
                        }
                    },
                ));
            if let Some(colour) = level_colour(cell.level) {
                square = square.style("background", colour);
            }
            // Named as the web's motion names it: its rise.
            square.finish(|square| square.part("grid i").into_any_element())
        });
        let months = grid.weeks.iter().map(|week| {
            let month = el(&STYLES, "").tag("span");
            match week.month {
                Some(at) => month.text(month_name(at)),
                None => month,
            }
        });

        let on_ink = self.on_ink.clone();
        let strip = InkStrip::new(sub(&id, "inks"), props.ink, {
            let on_ink = on_ink.clone();
            move |ink, window, cx| {
                if let Some(on_ink) = &on_ink {
                    on_ink(ink, window, cx);
                }
            }
        })
        .taken(
            props
                .taken
                .iter()
                .map(|(ink, whose)| (*ink, whose.clone()))
                .collect(),
        )
        .on_point({
            let pulse = pulse.clone();
            move |ink, window, cx| {
                pulse.update(cx, |pulse, _| pulse.pointed = ink);
                window.refresh();
            }
        })
        .on_roll({
            let pulse = pulse.clone();
            move |from, window, cx| {
                pulse.update(cx, |pulse, _| pulse.held = Some(from));
                window.refresh();
            }
        })
        .on_land({
            let pulse = pulse.clone();
            move |window, cx| {
                pulse.update(cx, |pulse, _| {
                    pulse.held = None;
                    pulse.landed += 1;
                });
                window.refresh();
            }
        });

        let mut mark = el(&STYLES, "mark")
            // The web names it by its class as the spring a landed roll gives it plays.
            .sampled("mark", 0)
            .styling(ProjectMark::new(props.seed.clone(), shown).size(72.));
        if landed > 0 {
            mark = mark.attr("data-landed", if landed % 2 == 1 { "odd" } else { "even" });
        }
        let who = el(&STYLES, "who")
            .child(mark)
            .child(el(&STYLES, "name").styling(field))
            .map_some(problem, |who, problem| {
                who.element(FieldError::new(sub(&id, "problem"), problem))
            })
            .map_some(count, |who, count| {
                who.child(el(&STYLES, "count").tag("span").text(count))
            });
        let chart = el(&STYLES, "chart")
            .child(
                el(&STYLES, "months")
                    .attr("aria-hidden", "true")
                    .children(months),
            )
            .child(
                el(&STYLES, "grid")
                    .id(sub(&id, "grid"))
                    .on(div()
                        .id(sub(&id, "grid"))
                        .role(Role::Image)
                        // Heard after its squares: a move none of them took is in a gap, on no day.
                        .on_mouse_move({
                            let pulse = pulse.clone();
                            move |_, window, cx| {
                                let gap = !pulse.read(cx).on_day && pulse.read(cx).day.is_some();
                                pulse.update(cx, |pulse, _| {
                                    if !pulse.on_day {
                                        pulse.day = None;
                                    }
                                    pulse.on_day = false;
                                });
                                if gap {
                                    window.refresh();
                                }
                            }
                        })
                        .on_hover({
                            let pulse = pulse.clone();
                            move |inside, window, cx| {
                                if !*inside {
                                    pulse.update(cx, |pulse, _| pulse.day = None);
                                    window.refresh();
                                }
                            }
                        })
                        .aria_label(said.chart(grid.total.map(f64::from), PULSE_WEEKS as f64)))
                    .observed()
                    .children(cells),
            )
            .child(
                el(&STYLES, "says")
                    .tag("span")
                    // `min-height: 1lh` of an empty line is read at the page's size, not its own 12px.
                    .style("min-height", "17.4px")
                    .map_some(says, |says, words| says.text(words)),
            );
        let stage = el(&STYLES, "stage")
            // The page's shade, under the light the stage's `radial-gradient` would put on it.
            .style("background", "var(--n-2)")
            .style("position", "relative")
            .child(
                el(&STYLES, "")
                    .style("position", "absolute")
                    .style("top", "0")
                    .style("left", "0")
                    .style("width", "100%")
                    .style("height", "100%")
                    .element(Picture::new(light(ink))),
            )
            .child(who)
            .child(chart);
        let key = {
            let (pulse, name, on_rename) = (pulse.clone(), name.clone(), self.on_rename.clone());
            let _ = (&name, &on_rename);
            move |event: &gpui_kit::KeyDownEvent, window: &mut Window, cx: &mut App| {
                // Escape puts back what was typed before it closes anything; with nothing typed, it goes on out.
                if event.keystroke.key == "escape" && pulse.read(cx).draft.is_some() {
                    cx.stop_propagation();
                    pulse.update(cx, |pulse, _| {
                        pulse.draft = None;
                        pulse.problem = None;
                        pulse.heard = None;
                        pulse.reset += 1;
                        pulse.refocus.set(true);
                    });
                    window.refresh();
                }
            }
        };
        let root =
            el(&STYLES, "pulse")
                .id(id.clone())
                .on(div().id(id.clone()).capture_key_down(key))
                .refine(&self.style)
                .style("--pulse-stage", css_rgb(ink))
                .style("--pulse-mark", format!("var(--mark-{})", shown.as_str()))
                .child(stage)
                .element(strip)
                .map_some(
                    props.error.filter(|error| !error.is_empty()),
                    |root, error| {
                        // The Problem's own `display: flex`, which a block's default would take over.
                        root.child(el(&STYLES, "problem").style("display", "flex").styling(
                            Problem::new(sub(&id, "error"), error).size(ProblemSize::Small),
                        ))
                    },
                );
        // Enter, in the field, keeps what was typed.
        let submit = {
            let (pulse, name, on_rename) = (pulse.clone(), name, self.on_rename);
            Rc::new(move |window: &mut Window, cx: &mut App| {
                keep(&pulse, false, &name, &on_rename, window, cx)
            })
        };
        Provide::new(Rc::new(Form::new(submit)), root)
    }
}

/// `Option::map` on a builder that goes on where there is nothing.
trait MapSome: Sized {
    fn map_some<T>(self, value: Option<T>, then: impl FnOnce(Self, T) -> Self) -> Self {
        match value {
            Some(value) => then(self, value),
            None => self,
        }
    }
}

impl MapSome for El {}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use gpui_kit::{ParentElement as _, Role, div, px};

    use super::{pulse::INK_WHEEL, *};
    use crate::harness::{after, app, click, frame, keys, named, open, press};

    type Log = Rc<RefCell<Vec<String>>>;

    /// The web tests' pulse of Kestrel, and what it heard.
    fn pulse<'a>(
        app: &'a mut gpui_kit::TestAppContext,
        renamed: &Log,
        inks: &Rc<RefCell<Vec<ProjectInk>>>,
    ) -> &'a mut gpui_kit::VisualTestContext {
        let (renamed, inks) = (renamed.clone(), inks.clone());
        let cx = open(app, move |_, _| {
            let (renamed, inks) = (renamed.clone(), inks.clone());
            let props = ProjectPulseProps {
                name: "Kestrel".into(),
                seed: "proj_1".into(),
                days: Some(Vec::new()),
                ..ProjectPulseProps::default()
            };
            div()
                .w(px(640.))
                .child(
                    ProjectPulse::new("pulse", props)
                        .on_rename(move |name, _, _| renamed.borrow_mut().push(name.to_string()))
                        .on_ink(move |ink, _, _| inks.borrow_mut().push(ink)),
                )
                .into_any_element()
        });
        frame(cx);
        cx
    }

    #[test]
    fn renames_nothing_when_the_name_typed_is_the_one_it_has() {
        let renamed = Log::default();
        let mut app = app();
        let cx = pulse(&mut app, &renamed, &Rc::default());
        let field = |cx: &mut gpui_kit::VisualTestContext| {
            named(cx, Role::TextInput, "Name").expect("the name's field")
        };
        click(field(cx).bounds.center(), cx);
        keys("ctrl-a backspace", cx);
        cx.simulate_input(" Kestrel ");
        frame(cx);
        keys("enter", cx);
        frame(cx);
        assert!(renamed.borrow().is_empty());
        assert_eq!(field(cx).node.value(), Some("Kestrel"));
        // The caret stays after it, as in an `<input>`.
        cx.simulate_input("!");
        frame(cx);
        assert_eq!(field(cx).node.value(), Some("Kestrel!"));
    }

    #[test]
    fn lands_a_roll_and_turns_to_a_dot_pressed_beside_the_wheel() {
        let inks = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let cx = pulse(&mut app, &Log::default(), &inks);
        let rolling = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| althar_kit::observe::dom(window))
                .iter()
                .any(|element| element.attrs.iter().any(|(name, _)| name == "data-rolling"))
        };
        press("Surprise me", cx);
        assert!(rolling(cx));
        for _ in 0..4 {
            after(Duration::from_millis(500), cx);
        }
        assert!(!rolling(cx));
        // Its end said, as a `transitionend` heard early, it lands there and then.
        press("Surprise me", cx);
        assert!(rolling(cx));
        cx.update(althar_kit::motion::end_all);
        frame(cx);
        assert!(!rolling(cx));
        // The wheel's copies either side are the pointer's alone: buttons in the page with no node of their own. The
        // strip holds the wheel over and over, so the dot's place in it says which ink it is.
        let dots: Vec<_> = cx
            .update(|window, _| althar_kit::observe::dom(window))
            .into_iter()
            .filter(|element| element.classes.iter().any(|class| class == "dot"))
            .collect();
        // One well inside the window: its ends are faded, under the chevrons.
        let (at, beside) = dots
            .iter()
            .enumerate()
            .filter(|(_, element)| element.node.is_none() && element.visible)
            .nth(4)
            .expect("a dot beside the wheel");
        inks.borrow_mut().clear();
        click(beside.bounds.center(), cx);
        assert_eq!(*inks.borrow(), [INK_WHEEL[at % INK_WHEEL.len()]]);
    }

    /// The ends move along the wheel and choose nothing; Space chooses the ink they reached.
    #[test]
    fn space_chooses_the_ink_the_keys_are_on() {
        let inks = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let cx = pulse(&mut app, &Log::default(), &inks);
        let chosen = cx
            .update(|window, _| althar_kit::observe::nodes(window))
            .into_iter()
            .find(|node| {
                node.node.role() == Role::RadioButton
                    && node.node.toggled() == Some(gpui_kit::accesskit::Toggled::True)
            })
            .expect("the chosen ink");
        click(chosen.bounds.center(), cx);
        inks.borrow_mut().clear();
        keys("end", cx);
        assert!(inks.borrow().is_empty());
        keys("space", cx);
        assert_eq!(*inks.borrow(), [INK_WHEEL[INK_WHEEL.len() - 1]]);
    }

    /// One that didn't go through is back in the field, to send again or put back; more typed since stays.
    #[test]
    fn a_name_that_didnt_go_through_stays_in_the_field() {
        let (renamed, unsent) = (Log::default(), Rc::new(RefCell::new(None)));
        let mut app = app();
        let (said, given) = (renamed.clone(), unsent.clone());
        let cx = open(&mut app, move |_, _| {
            let said = said.clone();
            let props = ProjectPulseProps {
                name: "Kestrel".into(),
                seed: "proj_1".into(),
                unsent: given.borrow().clone(),
                ..ProjectPulseProps::default()
            };
            div()
                .w(px(640.))
                .child(
                    ProjectPulse::new("pulse", props)
                        .on_rename(move |name, _, _| said.borrow_mut().push(name.to_string())),
                )
                .into_any_element()
        });
        frame(cx);
        let give = |name: Option<&str>, cx: &mut gpui_kit::VisualTestContext| {
            *unsent.borrow_mut() = name.map(|name| SharedString::from(name.to_owned()));
            cx.update(|window, _| window.refresh());
            frame(cx);
            frame(cx);
        };
        let value = |cx: &mut gpui_kit::VisualTestContext| {
            let field = named(cx, Role::TextInput, "Name").expect("the name's field");
            field.node.value().map(str::to_owned)
        };
        give(Some("Merlin"), cx);
        assert_eq!(value(cx).as_deref(), Some("Merlin"));
        let field = named(cx, Role::TextInput, "Name").expect("the name's field");
        click(field.bounds.center(), cx);
        keys("enter", cx);
        frame(cx);
        assert_eq!(*renamed.borrow(), ["Merlin"]);
        give(None, cx);
        assert_eq!(value(cx).as_deref(), Some("Kestrel"));
        give(Some("Merlin"), cx);
        keys("escape", cx);
        frame(cx);
        assert_eq!(value(cx).as_deref(), Some("Kestrel"));
        give(None, cx);
        keys("ctrl-a", cx);
        cx.simulate_input("Kite");
        frame(cx);
        give(Some("Merlin"), cx);
        assert_eq!(value(cx).as_deref(), Some("Kite"));
    }
}
