//! When an agent's sign-in ends, as its own status command says it (DEV-196; packages/runtime/src/agents/accounts/
//! signInEnding.ts), and the one warning Althar raises about it. The end shows quietly on the account's row all along; the
//! warning only within its last days, at most once at each of its stages. Put aside, it stays aside until the next stage;
//! a new sign-in, with an end of its own, starts again. Althar only reads and says: it never renews or holds a sign-in.

use althar_agents::dates::date_parse;
use althar_record::json::Json;

const DAY: i64 = 24 * 60 * 60 * 1000;

/// How long before the end an agent says the warning is raised: three days to sign in again, before a night's unattended
/// work stops, counted from the earliest the sign-in can end. Claude Code, the one agent that says, says the real end can
/// come up to three days before the date it gives, so six days before that date.
pub const WARN_WITHIN: i64 = 6 * DAY;

/// How early the real end can come before the date Claude Code gives: from then on, it can end any day.
const EARLIEST_BY: i64 = 3 * DAY;

/// The stages a warning is raised at, in order: put aside at one, it is raised again at a later one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// Within the warning's days.
    Soon,
    /// Any day now.
    Last,
    /// Past.
    Ended,
}

impl Stage {
    /// Its word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Soon => "soon",
            Self::Last => "last",
            Self::Ended => "ended",
        }
    }

    /// The stage a word is.
    pub fn of(word: &str) -> Option<Self> {
        [Self::Soon, Self::Last, Self::Ended]
            .into_iter()
            .find(|stage| stage.as_str() == word)
    }
}

/// Where a sign-in's end stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// Far off.
    Later,
    /// At one of the warning's stages.
    At(Stage),
}

/// What Althar keeps of a warning put aside, by account: the end it was about, and the stage it was at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warned {
    /// The end.
    pub ends_at: String,
    /// The stage.
    pub dismissed: Stage,
}

/// Where a sign-in's end stands at `now`. One whose check already says signed out within the warning's days has ended,
/// whatever the date: the real end can come before it, and the bar never says "ends by" while the row says signed out. None
/// for no end, or one that isn't a time.
pub fn ending_of(ends_at: Option<&str>, now: i64, signed_out: bool) -> Option<Ending> {
    let left = date_parse(ends_at?)? - now;
    Some(match left {
        left if left > WARN_WITHIN => Ending::Later,
        left if left <= 0 || signed_out => Ending::At(Stage::Ended),
        left if left <= EARLIEST_BY => Ending::At(Stage::Last),
        _ => Ending::At(Stage::Soon),
    })
}

/// The stage the warning about a sign-in ending at `ends_at` shows at, at `now`, given what was put aside of it: within its
/// last days or past, and not put aside at this stage or a later one for this same sign-in. A sign-in that ended shows it
/// still, until the person signs in again or puts it aside.
pub fn warning(
    ends_at: Option<&str>,
    warned: Option<&Warned>,
    now: i64,
    signed_out: bool,
) -> Option<Stage> {
    let Ending::At(stage) = ending_of(ends_at, now, signed_out)? else {
        return None;
    };
    let aside = warned.is_some_and(|warned| {
        Some(warned.ends_at.as_str()) == ends_at && warned.dismissed >= stage
    });
    (!aside).then_some(stage)
}

/// What was kept, read back; none for nothing, or something that isn't a warning. One kept before stages were is taken as
/// put aside at the first.
pub fn warned_of(value: Option<&str>) -> Option<Warned> {
    let kept = Json::parse(value?).ok()?;
    let dismissed = match kept.get("dismissed")? {
        Json::Text(word) => Stage::of(word)?,
        Json::Bool(true) => Stage::Soon,
        _ => return None,
    };
    let ends_at = kept.text_of("endsAt")?.to_owned();
    Some(Warned { ends_at, dismissed })
}
