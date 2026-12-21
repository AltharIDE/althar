//! `chrome/PlanGauge/plan.ts`: plan usage as the bar's gauge and its peek draw it, in the consumer's words: each agent
//! by the account work would start on, the one with the most room, and that account's tightest window.

use althar_kit::foundations::Brand;
use serde::Deserialize;

/// One window of an account, as the share left.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanWindow {
    pub id: String,
    /// The window, as a row names it: 5 hours, Week, Opus week.
    pub label: String,
    /// 0 to 100.
    pub left: f64,
    /// When it resets, as the consumer words a time: 14:00, Mon 09:00.
    pub until: Option<String>,
    /// The end of the window's row, short. Absent: `until`.
    pub resets: Option<String>,
    /// The same in full, for hover (no `title` is observed natively).
    pub resets_title: Option<String>,
    /// What stands where the bar would, for a window that has reset: "not checked since".
    pub note: Option<String>,
    /// How far through the window now is, 0 to 100.
    pub elapsed: Option<f64>,
    /// It has reset since it was read: no figure or bar.
    pub unread: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanAccount {
    pub id: String,
    /// Named only where the agent has several accounts.
    pub name: Option<String>,
    /// How old its numbers are, only where they are old.
    pub age: Option<String>,
    /// Why its numbers are missing or old, in one short line.
    pub fault: Option<String>,
    /// Its windows are the last good reading, which a read since failed to renew.
    pub stale: bool,
    /// Its sign-in has gone.
    pub signed_out: bool,
    pub windows: Vec<PlanWindow>,
}

/// An agent, by the account work on it would start on: its room is that account's tightest window.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanAgent {
    pub id: String,
    pub name: String,
    pub brand: Option<Brand>,
    /// 0 to 100.
    pub left: f64,
    /// The window that figure is of, as a sentence names it.
    pub limit: String,
    pub until: Option<String>,
    pub elapsed: Option<f64>,
    /// That account's name, where the agent has several.
    pub account: Option<String>,
    pub accounts: Vec<PlanAccount>,
    /// Why every account's numbers are missing or old, where it is the same for all.
    pub fault: Option<String>,
    /// Why no work can start on it, though numbers of its accounts are saved.
    pub stopped: Option<String>,
    /// Why it has no figure, though work can start on it.
    pub unread: Option<String>,
    /// Its plan is signed in and can run, but nothing reads how much of it is left.
    pub connected: Option<String>,
    /// A sign-in that stops it is put right from the row.
    pub sign_in: bool,
}

/// The agent with least room that work can start on, of those with a figure: the figure that counts.
pub fn first_running(agents: &[PlanAgent]) -> Option<&PlanAgent> {
    agents
        .iter()
        .find(|a| a.stopped.is_none() && a.unread.is_none() && a.connected.is_none())
}

/// Under this share left, the gauge is in full ink.
pub const SAY_UNDER: f64 = 10.;

/// How many of the gauge's five steps a share left lights: the share used, a step lit as soon as it is begun.
pub fn steps_used(left: f64, steps: u32) -> u32 {
    let steps_f = f64::from(steps);
    (((100. - left) / 100. * steps_f - 0.001).ceil()).clamp(0., steps_f) as u32
}

/// How far a plan window has run down: the share left, deeper in ink as it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageTone {
    Plenty,
    Half,
    Low,
    Critical,
    Last,
}

impl UsageTone {
    pub fn name(self) -> &'static str {
        match self {
            UsageTone::Plenty => "plenty",
            UsageTone::Half => "half",
            UsageTone::Low => "low",
            UsageTone::Critical => "critical",
            UsageTone::Last => "last",
        }
    }
}

/// The tone of a window with `left` percent of it left.
pub fn usage_tone(left: f64) -> UsageTone {
    if left <= 5. {
        UsageTone::Last
    } else if left <= 10. {
        UsageTone::Critical
    } else if left <= 25. {
        UsageTone::Low
    } else if left <= 50. {
        UsageTone::Half
    } else {
        UsageTone::Plenty
    }
}
