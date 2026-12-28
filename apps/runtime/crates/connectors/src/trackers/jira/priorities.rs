//! Jira's priorities, which each site names, by Althar's levels.

use althar_kit::js::trim;

use super::answers::Named;
use crate::model::Priority;

/// A level by a priority's name: today's five, the five before them, and the P0 to P4 some sites use.
fn known(name: &str) -> Option<Priority> {
    Some(match trim(name).to_lowercase().as_str() {
        "highest" | "blocker" | "urgent" | "p0" => Priority::Urgent,
        "high" | "critical" | "p1" => Priority::High,
        "medium" | "major" | "normal" | "p2" => Priority::Medium,
        "low" | "lowest" | "minor" | "trivial" | "p3" | "p4" => Priority::Low,
        "none" | "not a priority" => Priority::None,
        _ => return None,
    })
}

/// A priority's level by its name; a name of a site's own sits in the middle.
pub fn level_of(name: &str) -> Priority {
    known(name).unwrap_or(Priority::Medium)
}

/// The name a level goes by first, before any other a site's own priority of that level has: Jira's own five.
fn named(level: Priority) -> &'static str {
    match level {
        Priority::Urgent => "highest",
        Priority::High => "high",
        Priority::Medium => "medium",
        Priority::Low => "low",
        Priority::None => "none",
    }
}

/// A site's priority for a level: the one named as Jira names it, or else its first of that level.
pub(super) fn priority_for(priorities: &[Named], level: Priority) -> Option<&Named> {
    let own = |one: &&Named| trim(&one.name).to_lowercase() == named(level);
    let of_level = |one: &&Named| level_of(&one.name) == level;
    let mut each = priorities.iter();
    each.clone().find(own).or_else(|| each.find(of_level))
}
