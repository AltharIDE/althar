//! What a thread says as an agent runs out of usage, has little left, takes work over or gives it back.

use althar_agents::dates::date_parse;
use althar_agents::system::Variables;
use althar_agents::usage::WindowKind;
use jiff::Timestamp;
use jiff::fmt::strtime;
use jiff::tz::TimeZone;

use super::marks::Room;

/// How this computer tells the time: where it is, and how its country writes an hour and a day. The words around it are
/// English, so the days' and months' names are too, whatever the computer's language.
#[derive(Clone, Debug)]
pub struct Face {
    /// Where it is.
    pub zone: TimeZone,
    /// What a morning and an afternoon are called, where the hours go to twelve.
    pub halves: Option<(&'static str, &'static str)>,
    /// The month before its day, as in the United States.
    pub month_first: bool,
}

impl Face {
    /// This computer's own, by the language its host says, as an app opened from a Mac's Finder has none in its
    /// environment, else by the one its environment names; with none named, as the United States have it, which is what Node
    /// takes.
    pub fn here(language: Option<&str>, env: &Variables) -> Self {
        let named = ["LC_ALL", "LC_MESSAGES", "LANG"];
        let named = || named.into_iter().find_map(|name| env.said(name));
        let language = language.or_else(named).unwrap_or("en_US");
        Self::of(TimeZone::system(), language)
    }

    /// The one of a language and its country ("en_GB.UTF-8").
    pub fn of(zone: TimeZone, language: &str) -> Self {
        let named = language.split(['.', '@']).next().unwrap_or_default();
        let (halves, month_first) = match named.replace('-', "_").as_str() {
            "C" | "POSIX" | "en" | "en_US" | "en_PH" => (Some(("AM", "PM")), true),
            "en_CA" => (Some(("a.m.", "p.m.")), true),
            "en_AU" | "en_NZ" | "en_IN" | "en_SG" => (Some(("am", "pm")), false),
            _ => (None, false),
        };
        Self {
            zone,
            halves,
            month_first,
        }
    }
}

/// The time something is said at, which says whether a reset is today.
#[derive(Clone, Copy, Debug)]
pub struct Now<'a> {
    /// In milliseconds.
    pub at: i64,
    /// How the time is told.
    pub face: &'a Face,
}

/// When an agent is back, in the words a thread says it now: the time, and the day where it isn't today.
pub fn when_words(when: &str, now: Now<'_>) -> String {
    const SIX_DAYS: i64 = 6 * 24 * 60 * 60 * 1000;
    let face = now.face;
    let here = |at: i64| {
        let at = Timestamp::from_millisecond(at).ok()?;
        Some(at.to_zoned_datetime(face.zone.clone()))
    };
    let said = |at: i64| {
        let (then, today) = (here(at)?, here(now.at)?);
        let write = |how: &str| strtime::format(how, &then).ok();
        let time = match face.halves {
            None => write("%H:%M")?,
            Some((morning, afternoon)) => {
                let half = if then.hour() < 12 { morning } else { afternoon };
                format!("{} {half}", write("%-I:%M")?)
            }
        };
        if then.date() == today.date() {
            return Some(time);
        }
        let day = if at - now.at < SIX_DAYS {
            write("%A")?
        } else if face.month_first {
            write("%B %-d")?
        } else {
            write("%-d %B")?
        };
        Some(format!("{day}, {time}"))
    };
    date_parse(when)
        .and_then(said)
        .unwrap_or_else(|| when.to_owned())
}

/// Words that open a sentence.
pub fn capitalized(words: &str) -> String {
    let mut rest = words.chars();
    let first = rest.next().into_iter().flat_map(char::to_uppercase);
    first.chain(rest).collect()
}

/// A window as a sentence names it: "five-hour limit", "weekly Opus limit".
pub fn window_words(kind: WindowKind, label: Option<&str>) -> String {
    let length = match kind {
        WindowKind::FiveHour => "five-hour",
        WindowKind::Weekly => "weekly",
        WindowKind::Monthly => "monthly",
        WindowKind::Other => "",
    };
    let words = [length, label.unwrap_or_default()].into_iter();
    let named: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    let named = named.join(" ");
    let small = named.to_ascii_lowercase();
    let own = small.strip_suffix("limit").is_some_and(|before| {
        !before.ends_with(|last: char| last.is_ascii_alphanumeric() || last == '_')
    });
    if own {
        named
    } else {
        format!("{named} limit").trim().to_owned()
    }
}

/// How much an account has left, as a thread says it: "3% of its five-hour limit left, until 14:00".
pub fn room_words(room: &Room, now: Now<'_>) -> String {
    let left = left_words(room);
    match &room.resets_at {
        None => left,
        Some(resets_at) => format!("{left}, until {}", when_words(resets_at, now)),
    }
}

/// The same, without the reset.
fn left_words(room: &Room) -> String {
    let window = window_words(room.kind, room.label.as_deref());
    format!("{}% of its {window} left", room.left_percent.floor())
}

/// An agent on a model, as a handover names it.
#[derive(Clone, Copy, Debug)]
pub struct Who<'a> {
    /// Its agent's name.
    pub agent: &'a str,
    /// The model's, where it is known.
    pub model: Option<&'a str>,
}

impl Who<'_> {
    /// Who a thread names in a handover: the model, on its agent, where the model is known (both can change); else the agent.
    pub fn words(&self) -> String {
        match self.model {
            None => self.agent.to_owned(),
            Some(model) => format!("{model} on {}", self.agent),
        }
    }
}

/// Who takes work over.
#[derive(Clone, Copy, Debug)]
pub struct Taker<'a> {
    /// Who.
    pub who: Who<'a>,
    /// The review and the implementation use the same maker.
    pub own_work: bool,
    /// It leads only until the one out is back, which takes it back then.
    pub stands_in: bool,
    /// No other way to the model before had room.
    pub other_model: bool,
}

impl Taker<'_> {
    /// Who takes work over in a handover, and, where it is another model, that none of the ways to the one before had room.
    fn words(&self) -> String {
        let who = self.who.words();
        if self.other_model {
            format!("No other agent has room on that model, so {who}, a different model,")
        } else {
            who
        }
    }

    fn same_maker(&self, step: Option<OutStep>) -> &'static str {
        if self.own_work && matches!(step, Some(OutStep::Implement | OutStep::Review)) {
            ", with the review by the same maker"
        } else {
            ""
        }
    }
}

/// A step a usage limit stopped, as a thread says it: while it was at it, and the work that waits or moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutStep {
    /// Working on the task.
    Implement,
    /// Fixing what the review found.
    Settle,
    /// The review.
    Review,
}

impl OutStep {
    /// While it was at it.
    pub fn during(self) -> &'static str {
        match self {
            Self::Implement => "while working on the task",
            Self::Settle => "while fixing what the review found",
            Self::Review => "during the review",
        }
    }

    /// The work.
    pub fn work(self) -> &'static str {
        match self {
            Self::Implement => "the work",
            Self::Settle => "the fixes",
            Self::Review => "the review",
        }
    }

    /// That it does, or they do.
    pub fn waits(self) -> &'static str {
        match self {
            Self::Settle => "wait",
            _ => "waits",
        }
    }
}

fn work_of(step: Option<OutStep>) -> &'static str {
    step.map_or("the step", OutStep::work)
}

fn waits_of(step: Option<OutStep>) -> &'static str {
    step.map_or("waits", OutStep::waits)
}

/// What a thread says when a new step steers clear of an agent that is nearly out: who has how little left, until when, and
/// what Althar does: who takes the step instead, or that it waits for the reset.
pub fn low_words(
    from: &str,
    room: &Room,
    step: Option<OutStep>,
    to: Option<Taker<'_>>,
    now: Now<'_>,
) -> String {
    let work = work_of(step);
    if let Some(to) = to {
        let (left, taker) = (room_words(room, now), to.words());
        let maker = to.same_maker(step);
        return format!("{from} has {left}. {taker} takes {work} instead{maker}.");
    }
    let back = match &room.resets_at {
        None => format!("until {from} has room again"),
        Some(resets_at) => format!("until {}", when_words(resets_at, now)),
    };
    let (left, work, waits) = (left_words(room), capitalized(work), waits_of(step));
    format!("{from} has {left}. {work} {waits} {back}.")
}

/// What waits for an agent that is out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waits {
    /// The step it was on.
    Step {
        /// The project moves work on, but no other model was free to take it.
        nothing_free: bool,
    },
    /// The person's message.
    Message,
}

/// What Althar does about an agent that is out.
#[derive(Clone, Copy, Debug)]
pub enum Then<'a> {
    /// Nothing is said of it.
    Nothing,
    /// Another takes over.
    Takes(Taker<'a>),
    /// It waits.
    Waits(Waits),
}

/// What a thread says when an agent is out of usage: who, on which step, until when, and what Althar does about it: who
/// takes the work over, or that it waits.
pub fn out_words(
    from: &str,
    resets_at: Option<&str>,
    step: Option<OutStep>,
    then: Then<'_>,
    now: Now<'_>,
) -> String {
    let during = step.map_or(String::new(), |step| format!(" {}", step.during()));
    let out = format!("{from} ran out of usage{during}");
    let back = resets_at.map(|resets_at| when_words(resets_at, now));
    let said_until = back
        .as_ref()
        .map_or(String::new(), |back| format!(", until {back}"));
    let waits = match then {
        Then::Nothing => return format!("{out}{said_until}."),
        Then::Takes(to) => {
            let work = step.map_or(String::new(), |step| format!("{} ", step.work()));
            let stands_in = match (to.stands_in, &back) {
                (false, _) => String::new(),
                (true, None) => format!(" until {from} is back"),
                (true, Some(_)) => " until then".to_owned(),
            };
            let (taker, maker) = (to.words(), to.same_maker(step));
            return format!("{out}{said_until}. {taker} takes {work}over{stands_in}{maker}.");
        }
        Then::Waits(waits) => waits,
    };
    let until = match back {
        None => format!("until {from} is back"),
        Some(back) => format!("until {back}"),
    };
    let (work, verb) = (work_of(step), waits_of(step));
    match waits {
        Waits::Message => format!("{out}. Your message waits {until}."),
        Waits::Step { nothing_free: true } => {
            format!("{out}. No other model is free: {work} {verb} {until}.")
        }
        Waits::Step { .. } => format!("{out}. {} {verb} {until}.", capitalized(work)),
    }
}

/// What a thread says when the lead a task was given takes the thread back from the one that stood in for it: it has usage
/// again, or (`stalled`) the step it ended without its report is over.
pub fn back_words(given: Who<'_>, stand_in: Who<'_>, stalled: bool) -> String {
    let (given, stand_in) = (given.words(), stand_in.words());
    if stalled {
        format!("The step {stand_in} took over is done: {given} leads again.")
    } else {
        format!("{given} has usage again and takes over again from {stand_in}.")
    }
}

/// What a thread says when a step's agent ended twice without its report (once after it was reminded), and Althar handed the
/// step on: who failed, and who takes the work over. Each named by its model where known; by its agent too where the two are
/// the same model, as through two of OpenCode's providers. `did` is what it last did, where its thread says anything.
pub fn no_report_words(
    from: Who<'_>,
    to: Who<'_>,
    step: Option<OutStep>,
    did: Option<&str>,
) -> String {
    let same = from.model.is_some() && from.model == to.model;
    let name = |who: Who<'_>| match who.model {
        Some(model) if !same => model.to_owned(),
        _ => who.words(),
    };
    let did = did.map_or(String::new(), |did| format!(" {did}"));
    let (from, to, work) = (name(from), name(to), work_of(step));
    format!("{from} ended twice without a report.{did} {to} takes {work} over.")
}

/// Why the agent itself can't take work, not only its model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentOff {
    /// Turned off as a whole.
    Off,
    /// Left with no account.
    NoAccount,
}

/// Where work goes on: the same model through another agent, or another model where none has it.
#[derive(Clone, Copy, Debug)]
pub struct Onto<'a> {
    /// Who.
    pub who: Who<'a>,
    /// Another model.
    pub other_model: bool,
}

/// What a thread says when the model work was given is turned off for its agent, or its agent itself is: it carries on
/// through another agent that has it, or, where none has, which model it goes on instead.
pub fn route_words(from: Who<'_>, to: Option<Onto<'_>>, off: Option<AgentOff>) -> String {
    if let Some(why) = off {
        let off = match why {
            AgentOff::NoAccount => format!("{} has no account here", from.agent),
            AgentOff::Off => format!("{} is turned off", from.agent),
        };
        let Some(to) = to else {
            return format!("{off}, and no other agent has room to take the work.");
        };
        return match to.who.model {
            Some(model) if !to.other_model => {
                format!("{off}: {model} carries on through {}.", to.who.agent)
            }
            _ => format!("{off}, so {} takes the work over.", to.who.words()),
        };
    }
    let model = from.model.unwrap_or("Its model");
    let off = format!("{model} is turned off for {}", from.agent);
    match to {
        None => format!("{off}, and no other agent with room offers it."),
        Some(to) if !to.other_model => {
            format!("{off}: it carries on through {}.", to.who.agent)
        }
        Some(to) => format!(
            "{off}, and no other agent with room offers it, so {}, a different model, takes the work over.",
            to.who.words()
        ),
    }
}

/// What a thread says where the agent the work was given stopped listing its model, and still didn't when asked again a
/// while: it carries on with the same model through another agent.
pub fn gone_words(from: Who<'_>, to: &str) -> String {
    let model = from.model.unwrap_or("its model");
    format!(
        "{} stopped listing {model}: it carries on through {to}.",
        from.agent
    )
}
