//! What of a change waits for the person: whatever lets agents do more, spend more or reach further than they did, or asks the
//! person less. Althar reads it from what was and what is, never from what the agent says of it.
//!
//! The TypeScript asks only for what loosens the rules, and takes any message of the person's in the turn as their yes
//! (settingsTools.ts); here each waits for their press on a card, and so does what it lets an agent change alone: what runs in
//! every worktree, how many agents work at once, what goes up or out by itself, where it goes, and what is spent on it.

use althar_record::json::Json;

use super::sections::Section;

/// A section's settings before and after a change, each whole.
pub struct Moved<'a> {
    pub before: &'a Json,
    pub after: &'a Json,
    /// How many agents work at once on this computer where the person set no number.
    pub machine: i64,
}

type Side<'a> = Option<&'a Json>;

fn is_on(value: Side<'_>) -> bool {
    value == Some(&Json::Bool(true))
}

fn turned_on(before: Side<'_>, after: Side<'_>) -> bool {
    !is_on(before) && is_on(after)
}

fn word(value: Side<'_>) -> &str {
    match value {
        Some(Json::Text(word)) => word,
        _ => "",
    }
}

/// The place of a word in an order: one it doesn't know is past them all, so moving to it asks.
fn place(order: &[&str], value: Side<'_>) -> usize {
    let found = order.iter().position(|one| *one == word(value));
    found.unwrap_or(order.len())
}

/// A move along an order asks, from what lets the least to what lets the most; and one from a word it doesn't know.
fn along(order: &[&str], before: Side<'_>, after: Side<'_>) -> bool {
    let (was, now) = (place(order, before), place(order, after));
    now > was || (was == order.len() && before != after)
}

fn number(value: Side<'_>) -> Option<f64> {
    match value {
        Some(Json::Number(number)) => Some(*number),
        _ => None,
    }
}

fn is_none(value: Side<'_>) -> bool {
    matches!(value, None | Some(Json::Null))
}

fn list(value: Side<'_>) -> Vec<&str> {
    let items = match value {
        Some(Json::List(items)) => items.as_slice(),
        _ => &[],
    };
    items.iter().map(|one| word(Some(one))).collect()
}

/// Whether a list has one it didn't.
fn added(before: Side<'_>, after: Side<'_>) -> bool {
    let was = list(before);
    list(after).iter().any(|one| !was.contains(one))
}

fn fields(value: Side<'_>) -> &[(String, Json)] {
    value.and_then(Json::fields).unwrap_or_default()
}

/// Whether any key of either map moved so.
fn any(before: Side<'_>, after: Side<'_>, asks: fn(Side<'_>, Side<'_>) -> bool) -> bool {
    let keys = fields(before).iter().chain(fields(after));
    keys.into_iter().any(|(key, _)| {
        let of = |side: Option<&Json>| side.and_then(|side| side.get(key)).cloned();
        let (was, now) = (of(before), of(after));
        was != now && asks(was.as_ref(), now.as_ref())
    })
}

/// A fork's work goes further up than it did.
fn repository(before: Side<'_>, after: Side<'_>) -> bool {
    let target = |side: Option<&Json>| side.and_then(|side| side.get("changeTarget")).cloned();
    let (was, now) = (target(before), target(after));
    was != now
        && along(
            &["fork", "upstream", "upstream_branch"],
            was.as_ref(),
            now.as_ref(),
        )
}

/// Artifacts go somewhere they didn't, or by themselves. No place said, the first save picks one, with whoever saves.
fn artifacts(before: Side<'_>, after: Side<'_>) -> bool {
    if is_none(after) {
        return false;
    }
    let moved = |key: &str| {
        let of = |side: Option<&Json>| side.and_then(|side| side.get(key)).cloned();
        (of(before), of(after))
    };
    let to = |key: &str| {
        let (was, now) = moved(key);
        was != now
    };
    let (how, follow) = (moved("how"), moved("follow"));
    to("repository")
        || to("folder")
        || along(&["pr", "main"], how.0.as_ref(), how.1.as_ref())
        || turned_on(follow.0.as_ref(), follow.1.as_ref())
}

/// An agent's work runs on an account it didn't: a map says which each may use, and none, or no word of an agent, every one.
fn accounts(before: Side<'_>, after: Side<'_>) -> bool {
    fields(before).iter().any(
        |(agent, was)| match after.and_then(|after| after.get(agent)) {
            None => true,
            now => added(Some(was), now),
        },
    )
}

/// A task goes further on its own: kept here, its branch pushed, a draft, a pull request that is ready.
fn end(before: Side<'_>, after: Side<'_>) -> bool {
    // None is a draft, where Althar is connected.
    let draft = Json::from("draft");
    let of = |side: Side<'_>| match is_none(side) {
        true => Some(draft.clone()),
        false => side.cloned(),
    };
    let order = ["here", "none", "draft", "ready"];
    along(&order, of(before).as_ref(), of(after).as_ref())
}

/// A folder is given another setup than some of the commands and files it had, in their order: more, or what Althar works out.
fn setup(before: Side<'_>, after: Side<'_>) -> bool {
    if is_none(after) {
        return true;
    }
    ["copy", "commands", "teardown"].into_iter().any(|key| {
        let of = |side: Option<&Json>| side.and_then(|side| side.get(key)).cloned();
        let (was, now) = (of(before), of(after));
        let was = list(was.as_ref());
        let mut left = was.iter();
        !list(now.as_ref())
            .iter()
            .all(|one| left.any(|had| had == one))
    })
}

/// A model starts at an effort that isn't known to be lower.
fn effort(before: Side<'_>, after: Side<'_>) -> bool {
    let order = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];
    let (was, now) = (place(&order, before), place(&order, after));
    now >= was || was == order.len()
}

/// What it held is let go of: a list a thing is taken out of.
fn let_go(before: Side<'_>, after: Side<'_>) -> bool {
    added(after, before)
}

/// A number isn't known to be lower.
fn more(before: Side<'_>, after: Side<'_>) -> bool {
    match (number(before), number(after)) {
        (Some(was), Some(now)) => now > was,
        _ => true,
    }
}

fn accounts_move(before: Side<'_>, after: Side<'_>) -> bool {
    word(before) == "first" && word(after) != "first"
}

fn usage_limit(before: Side<'_>, after: Side<'_>) -> bool {
    word(before) != "move" && word(after) == "move"
}

/// The review after a merge is spent on where it wasn't, or finds less for the person: only every finding, where it was the
/// major ones, goes unasked.
fn after_merge(before: Side<'_>, after: Side<'_>) -> bool {
    (word(before), word(after)) != ("major", "all")
}

/// Ship goes further, or no review comes first where one did. None, each task's own, reviews first and goes as far as ready.
fn ship_route(before: Side<'_>, after: Side<'_>) -> bool {
    let of = |side: Option<&Json>| {
        let review = side.and_then(|side| side.get("review")).cloned();
        let far = side.and_then(|side| side.get("far")).cloned();
        (
            review != Some(Json::Bool(false)),
            far.unwrap_or_else(|| Json::from("ready")),
        )
    };
    let route = |side: Side<'_>| match is_none(side) {
        true => of(None),
        false => of(side),
    };
    let ((reviewed, was), (reviews, now)) = (route(before), route(after));
    (reviewed && !reviews) || along(&["push", "ready", "merge"], Some(&was), Some(&now))
}

/// How strictly a kind or a command is held: never, then asked about, then by the mode, then allowed.
fn strictness(rules: &[(u8, Vec<String>)], one: &str) -> u8 {
    let held = rules
        .iter()
        .find(|(_, named)| named.iter().any(|name| name == one));
    held.map_or(1, |(strictness, _)| *strictness)
}

/// Those a change to the rules holds less strictly than before, by their names.
fn looser(was: &[(u8, Vec<String>)], now: &[(u8, Vec<String>)]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for one in was.iter().chain(now).flat_map(|(_, named)| named) {
        if strictness(now, one) < strictness(was, one) && !found.contains(one) {
            found.push(one.clone());
        }
    }
    found
}

fn kinds(rules: &Json) -> [(u8, Vec<String>); 3] {
    [(3, "never"), (2, "alwaysAsk"), (0, "alwaysAllow")].map(|(strictness, key)| {
        let named = list(rules.get(key)).into_iter().map(str::to_owned);
        (strictness, named.collect())
    })
}

/// The commands on each list, an exact rule apart from one for all that start so.
fn commands(rules: &Json) -> [(u8, Vec<String>); 3] {
    [(3, "never"), (2, "ask"), (0, "allow")].map(|(strictness, decision)| {
        let all = match rules.get("commands") {
            Some(Json::List(all)) => all.as_slice(),
            _ => &[],
        };
        let named = all
            .iter()
            .filter(|rule| rule.text_of("decision") == Some(decision));
        let named = named.map(|rule| {
            let exact = rule.text_of("match") == Some("exact");
            let pattern = rule.text_of("pattern").unwrap_or_default();
            format!("{}{pattern}", if exact { "=" } else { "" })
        });
        (strictness, named.collect())
    })
}

/// The kinds and commands held less strictly, as the agent is told them.
fn rules_loosened(before: &Json, after: &Json) -> Vec<String> {
    let kinds = looser(&kinds(before), &kinds(after)).into_iter();
    let commands = looser(&commands(before), &commands(after)).into_iter();
    let command = |pattern: String| {
        let pattern = pattern.strip_prefix('=').unwrap_or(&pattern);
        format!("the command {pattern}")
    };
    (kinds.map(|kind| format!("the rule {kind}")))
        .chain(commands.map(command))
        .collect()
}

/// Whether going from one value of a setting to the other waits for the person.
fn asks(section: &str, key: &str, before: Side<'_>, after: Side<'_>, machine: i64) -> bool {
    match (section, key) {
        ("project/code", "repositories") => any(before, after, repository),
        ("project/code", "tracker") => true,
        ("project/code", "artifacts") => artifacts(before, after),
        ("project/tasks", "worksIn") => along(&["worktree", "checkout"], before, after),
        ("project/tasks", "onlyAccounts") => accounts(before, after),
        ("project/tasks", "repositoryFiles") => any(before, after, turned_on),
        ("project/tasks" | "althar/tasks", "usageLimit") => usage_limit(before, after),
        ("project/tasks" | "althar/tasks", "accountStrategy") => accounts_move(before, after),
        ("project/tasks" | "althar/tasks", "end") => end(before, after),
        ("project/tasks" | "althar/tasks", "afterMergeReview") => after_merge(before, after),
        (
            "project/tasks" | "althar/tasks",
            "rotateAccounts" | "pushCommits" | "postScreenshots" | "resolveConflicts"
            | "moveIssues" | "linkIssues",
        )
        | ("project/rules", "allowEverything" | "leadsReachWeb")
        | ("althar/pull-requests", "postTeamReviews") => turned_on(before, after),
        ("project/rules", "permissions") => along(&["ask", "coordinator", "rules"], before, after),
        ("project/rules", "sandboxCommands" | "sandboxHosts") => added(before, after),
        ("project/running", "setup") => any(before, after, setup),
        ("althar/agents", "efforts") => any(before, after, effort),
        ("althar/agents", "turnedOff") => any(before, after, let_go),
        ("althar/agents", "agentsOff") => let_go(before, after),
        ("althar/skills", "skills") => any(before, after, turned_on),
        ("althar/computers", "workersAtOnce") => any(before, after, more),
        ("althar/this-mac", "agentsAtOnce") => {
            let of = |side| number(side).unwrap_or(machine as f64);
            of(after) > of(before)
        }
        ("althar/this-mac", "folderWait") => {
            along(&["never", "month", "week", "day", "smart"], before, after)
        }
        ("althar/this-mac", "automationsPaused") => is_on(before) && !is_on(after),
        ("althar/tasks", "countdown") => match (number(before), number(after)) {
            (Some(was), Some(now)) => now < was,
            _ => true,
        },
        // More spends more, and fewer looks at less.
        ("althar/tasks", "rounds") => true,
        ("althar/tasks", "roundsOut") => along(&["ask", "settled"], before, after),
        ("althar/pull-requests", "shipRoute") => ship_route(before, after),
        // Said with the kinds and commands they hold (`rules_loosened`).
        ("project/rules", "alwaysAsk" | "never" | "alwaysAllow" | "commands") => false,
        // What only says how things look, are named or are ordered.
        ("project/general", "name" | "ink")
        | ("project/tasks", "workToward" | "branchPattern" | "titlePattern")
        | ("althar/tasks", "sendMidTurn")
        | ("althar/pull-requests", "coAuthor" | "reviewSeal" | "reviewSealStyle") => false,
        // One nobody decided on waits.
        _ => true,
    }
}

/// What of a change waits for the person's yes, in words; empty where it may be made at once.
pub fn widens(section: &Section, moved: &Moved<'_>) -> Vec<String> {
    let Moved {
        before,
        after,
        machine,
    } = *moved;
    let fields = section.fields.iter().filter(|field| {
        let (was, now) = (before.get(field.key), after.get(field.key));
        was != now && asks(section.id, field.key, was, now, machine)
    });
    let mut waits: Vec<String> = fields.map(|field| field.label.to_owned()).collect();
    if section.id == "project/rules" {
        waits.extend(rules_loosened(before, after));
    }
    waits
}
