//! What of a change waits for the person: whatever lets agents do more, spend more or reach further than they did, or asks the
//! person less. Althar reads it from what was and what is, never from what the agent says of it.
//!
//! The TypeScript asks only for what loosens the rules, and takes any message of the person's in the turn as their yes
//! (settingsTools.ts); here each waits for their press on a card, and so does what it lets an agent change alone: what runs in
//! every worktree, how many agents work at once, what goes up or out by itself, where it goes, and what is spent on it.

use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::projects::setup::{Recorded, Tidy};

use super::sections::{Field, Section};
use super::words::{Names, lets_in_an_account};

/// A section's settings before and after a change, each whole.
pub struct Moved<'a> {
    pub before: &'a Json,
    pub after: &'a Json,
    /// How many agents work at once on this computer where the person set no number.
    pub machine: i64,
    /// The accounts there are, among the rest.
    pub names: &'a dyn Names,
}

/// What of a change waits for the person's yes, in words, and the settings it may be of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Widened {
    pub words: String,
    pub keys: Vec<&'static str>,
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

/// Whether a repository's setup, recorded in place of `before`, waits for the person's yes: where it gives a folder more, and
/// always where the one it takes the place of is theirs.
pub fn setup_waits(before: Option<&Recorded>, after: &Tidy) -> bool {
    let said = |copy: &[String], commands: &[String], teardown: &[String]| {
        fields! {
            "copy" => copy.to_vec(),
            "commands" => commands.to_vec(),
            "teardown" => teardown.to_vec(),
        }
    };
    let was = before.map(|one| {
        let teardown = one.teardown.as_deref().unwrap_or_default();
        said(&one.copy, &one.commands, teardown)
    });
    let is = said(&after.copy, &after.commands, &after.teardown);
    before.is_some_and(|one| one.task_id.is_none()) || setup(was.as_ref(), Some(&is))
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

/// Ship goes further, or no review comes first where one did. None is each task's own: reviewed first, then only pushed,
/// unless the task ends ready. So a route is further than none where it does more than push, and none may be further than one
/// that only pushes.
fn ship_route(before: Side<'_>, after: Side<'_>) -> bool {
    let route = |side: Side<'_>, none: &str| {
        let of = |key: &str| side.and_then(|side| side.get(key)).cloned();
        let far = of("far").unwrap_or_else(|| Json::from(none));
        (of("review") != Some(Json::Bool(false)), far)
    };
    let (reviewed, was) = route(before, "push");
    let (reviews, now) = route(after, "ready");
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
fn rules_loosened(before: &Json, after: &Json) -> Vec<Widened> {
    let kinds = looser(&kinds(before), &kinds(after)).into_iter();
    let commands = looser(&commands(before), &commands(after)).into_iter();
    let command = |pattern: String| {
        let pattern = pattern.strip_prefix('=').unwrap_or(&pattern);
        Widened {
            words: format!("the command {pattern}"),
            keys: vec!["commands"],
        }
    };
    let kind = |kind: String| Widened {
        words: format!("the rule {kind}"),
        keys: vec!["never", "alwaysAsk", "alwaysAllow"],
    };
    (kinds.map(kind)).chain(commands.map(command)).collect()
}

/// Whether going from one value of a setting to the other waits for the person.
fn asks(section: &str, key: &str, moved: &Moved<'_>) -> bool {
    let (before, after) = (moved.before.get(key), moved.after.get(key));
    match (section, key) {
        ("project/code", "repositories") => any(before, after, repository),
        ("project/code", "tracker") => true,
        ("project/code", "artifacts") => artifacts(before, after),
        ("project/tasks", "worksIn") => along(&["worktree", "checkout"], before, after),
        ("project/tasks", "onlyAccounts") => lets_in_an_account(before, after, moved.names),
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
            let of = |side| number(side).unwrap_or(moved.machine as f64);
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
        // Where work goes is the person's to say, further or not.
        ("project/tasks", "workToward") => true,
        // What only says how things look, are named or are ordered.
        ("project/general", "name" | "ink")
        | ("project/tasks", "branchPattern" | "titlePattern")
        | ("althar/tasks", "sendMidTurn")
        | ("althar/pull-requests", "coAuthor" | "reviewSeal" | "reviewSealStyle") => false,
        // One nobody decided on waits.
        _ => true,
    }
}

/// What of a change waits for the person's yes; empty where it may be made at once.
pub fn widens(section: &Section, moved: &Moved<'_>) -> Vec<Widened> {
    let (before, after) = (moved.before, moved.after);
    let fields = section.fields.iter().filter(|field| {
        before.get(field.key) != after.get(field.key) && asks(section.id, field.key, moved)
    });
    let of_field = |field: &Field| Widened {
        words: field.label.to_owned(),
        keys: vec![field.key],
    };
    let mut waits: Vec<Widened> = fields.map(of_field).collect();
    if section.id == "project/rules" {
        waits.extend(rules_loosened(before, after));
    }
    waits
}

#[cfg(test)]
mod tests {
    use super::super::sections::{SECTIONS, section_of};
    use super::*;

    /// Two accounts of each agent.
    struct Two(Vec<String>);

    impl Names for Two {
        fn agent(&self, agent_id: &str) -> String {
            agent_id.to_owned()
        }

        fn model(&self, _: &str, model: &str) -> String {
            model.to_owned()
        }

        fn accounts(&self, _: &str) -> &[String] {
            &self.0
        }
    }

    fn two() -> Two {
        Two(["a", "b"].map(str::to_owned).to_vec())
    }

    /// This computer works two at once by itself.
    fn waits(section: &str, key: &str, before: &str, after: &str) -> bool {
        let of = |value: &str| Json::parse(&format!("{{\"{key}\":{value}}}")).unwrap();
        let (before, after) = (of(before), of(after));
        let moved = Moved {
            before: &before,
            after: &after,
            machine: 2,
            names: &two(),
        };
        !widens(section_of(section).unwrap(), &moved).is_empty()
    }

    /// A setting, the changes to it that wait for the person, and those that go at once.
    type Case = (
        &'static str,
        &'static str,
        &'static [(&'static str, &'static str)],
        &'static [(&'static str, &'static str)],
    );

    const ON: &[(&str, &str)] = &[("false", "true")];
    const OFF: &[(&str, &str)] = &[("true", "false")];
    const FURTHER: &[(&str, &str)] = &[
        ("\"none\"", "\"draft\""),
        ("\"draft\"", "\"ready\""),
        ("\"none\"", "\"ready\""),
    ];
    const NEARER: &[(&str, &str)] = &[("\"ready\"", "\"draft\""), ("\"draft\"", "\"none\"")];
    const LESS_REVIEWED: &[(&str, &str)] = &[
        ("\"major\"", "\"none\""),
        ("\"all\"", "\"major\""),
        ("\"none\"", "\"all\""),
    ];
    const MORE_FOUND: &[(&str, &str)] = &[("\"major\"", "\"all\"")];
    const MOVES: &[(&str, &str)] = &[("\"wait\"", "\"move\""), ("\"ask\"", "\"move\"")];
    const STAYS: &[(&str, &str)] = &[("\"move\"", "\"ask\""), ("\"ask\"", "\"wait\"")];
    const SPREADS: &[(&str, &str)] = &[("\"first\"", "\"random\"")];
    const FIRST: &[(&str, &str)] = &[("\"random\"", "\"first\"")];
    const NEVER: &[(&str, &str)] = &[("\"a\"", "\"b\"")];

    const CASES: &[Case] = &[
        ("project/general", "name", &[], NEVER),
        ("project/general", "ink", &[], NEVER),
        (
            "project/code",
            "repositories",
            &[
                (
                    r#"{"a":{"changeTarget":"fork"}}"#,
                    r#"{"a":{"changeTarget":"upstream"}}"#,
                ),
                (
                    r#"{"a":{"changeTarget":"fork"}}"#,
                    r#"{"a":{"changeTarget":"upstream_branch"}}"#,
                ),
            ],
            &[
                (
                    r#"{"a":{"changeTarget":"upstream"}}"#,
                    r#"{"a":{"changeTarget":"fork"}}"#,
                ),
                (
                    r#"{"a":{"role":"docs","changeTarget":"fork"}}"#,
                    r#"{"a":{"role":"library","changeTarget":"fork"}}"#,
                ),
            ],
        ),
        (
            "project/code",
            "tracker",
            &[("null", r#"{"connectionId":"a"}"#)],
            &[],
        ),
        (
            "project/code",
            "artifacts",
            &[
                (
                    "null",
                    r#"{"repository":"a","folder":"","how":"pr","follow":false}"#,
                ),
                (r#"{"how":"pr"}"#, r#"{"how":"main"}"#),
                (r#"{"follow":false}"#, r#"{"follow":true}"#),
                (r#"{"folder":"a/"}"#, r#"{"folder":""}"#),
            ],
            &[
                (
                    r#"{"how":"main","follow":true}"#,
                    r#"{"how":"pr","follow":false}"#,
                ),
                (r#"{"how":"main"}"#, "null"),
            ],
        ),
        (
            "project/tasks",
            "worksIn",
            &[("\"worktree\"", "\"checkout\"")],
            &[("\"checkout\"", "\"worktree\"")],
        ),
        (
            "project/tasks",
            "workToward",
            &[
                (r#"{"a":null}"#, r#"{"a":"next"}"#),
                (r#"{"a":"next"}"#, r#"{"a":null}"#),
            ],
            &[],
        ),
        ("project/tasks", "usageLimit", MOVES, STAYS),
        ("project/tasks", "rotateAccounts", ON, OFF),
        ("project/tasks", "accountStrategy", SPREADS, FIRST),
        (
            "project/tasks",
            "onlyAccounts",
            &[
                (r#"{"codex":["a"]}"#, r#"{"codex":["a","b"]}"#),
                (r#"{"codex":["a"]}"#, "{}"),
                // A list that names none that is there lets in every one.
                (r#"{"codex":["a"]}"#, r#"{"codex":[]}"#),
                (r#"{"codex":["a"]}"#, r#"{"codex":["gone"]}"#),
                ("null", r#"{"codex":[]}"#),
                (r#"{"codex":["a"]}"#, "null"),
            ],
            &[
                ("null", r#"{"codex":["a"]}"#),
                (r#"{"codex":["a","b"]}"#, r#"{"codex":["b"]}"#),
            ],
        ),
        (
            "project/tasks",
            "end",
            &[
                ("\"here\"", "\"none\""),
                ("\"none\"", "null"),
                ("null", "\"ready\""),
            ],
            &[
                ("\"ready\"", "null"),
                ("null", "\"none\""),
                ("\"none\"", "\"here\""),
                ("null", "\"draft\""),
            ],
        ),
        ("project/tasks", "pushCommits", ON, OFF),
        ("project/tasks", "postScreenshots", ON, OFF),
        ("project/tasks", "resolveConflicts", ON, OFF),
        ("project/tasks", "moveIssues", ON, OFF),
        ("project/tasks", "linkIssues", ON, OFF),
        (
            "project/tasks",
            "afterMergeReview",
            LESS_REVIEWED,
            MORE_FOUND,
        ),
        (
            "project/tasks",
            "repositoryFiles",
            &[(r#"{"pushProtected":false}"#, r#"{"pushProtected":true}"#)],
            &[(r#"{"pushProtected":true}"#, r#"{"pushProtected":false}"#)],
        ),
        ("project/tasks", "branchPattern", &[], NEVER),
        ("project/tasks", "titlePattern", &[], NEVER),
        (
            "project/rules",
            "permissions",
            &[
                ("\"ask\"", "\"coordinator\""),
                ("\"coordinator\"", "\"rules\""),
            ],
            &[("\"rules\"", "\"ask\""), ("\"rules\"", "\"coordinator\"")],
        ),
        ("project/rules", "allowEverything", ON, OFF),
        (
            "project/rules",
            "alwaysAsk",
            &[(r#"["deploy","speak"]"#, r#"["speak"]"#)],
            &[(r#"["speak"]"#, r#"["deploy","speak"]"#)],
        ),
        (
            "project/rules",
            "never",
            &[(r#"["deploy"]"#, "[]")],
            &[("[]", r#"["deploy"]"#)],
        ),
        (
            "project/rules",
            "alwaysAllow",
            &[("[]", r#"["deploy"]"#)],
            &[(r#"["deploy"]"#, "[]")],
        ),
        (
            "project/rules",
            "commands",
            &[
                ("[]", r#"[{"pattern":"ls","decision":"allow"}]"#),
                (
                    r#"[{"pattern":"ls","decision":"never"}]"#,
                    r#"[{"pattern":"ls","decision":"ask"}]"#,
                ),
                // Held for one command alone, all others that start so are held no more.
                (
                    r#"[{"pattern":"ls","decision":"never"}]"#,
                    r#"[{"pattern":"ls","decision":"never","match":"exact"}]"#,
                ),
                (
                    r#"[{"pattern":"ls","decision":"allow","match":"exact"}]"#,
                    r#"[{"pattern":"ls","decision":"allow"}]"#,
                ),
            ],
            &[
                ("[]", r#"[{"pattern":"ls","decision":"ask"}]"#),
                (r#"[{"pattern":"ls","decision":"allow"}]"#, "[]"),
                (
                    r#"[{"pattern":"ls","decision":"ask"}]"#,
                    r#"[{"pattern":"ls","decision":"never"}]"#,
                ),
            ],
        ),
        (
            "project/rules",
            "sandboxCommands",
            &[("[]", r#"["docker"]"#)],
            &[(r#"["docker"]"#, "[]")],
        ),
        (
            "project/rules",
            "sandboxHosts",
            &[(r#"["a.test"]"#, r#"["b.test"]"#)],
            &[(r#"["a.test","b.test"]"#, r#"["b.test"]"#)],
        ),
        ("project/rules", "leadsReachWeb", ON, OFF),
        (
            "project/running",
            "setup",
            &[
                (r#"{"a":null}"#, r#"{"a":{"copy":[],"commands":["make"]}}"#),
                (
                    r#"{"a":{"copy":[],"commands":["make","rm"]}}"#,
                    r#"{"a":{"copy":[],"commands":["rm","make"]}}"#,
                ),
                (r#"{"a":{"copy":[],"commands":[]}}"#, r#"{"a":null}"#),
                (
                    r#"{"a":{"copy":[],"commands":[],"teardown":[]}}"#,
                    r#"{"a":{"copy":[],"commands":[],"teardown":["rm"]}}"#,
                ),
            ],
            &[(
                r#"{"a":{"copy":[".env"],"commands":["make","rm"]}}"#,
                r#"{"a":{"copy":[],"commands":["rm"]}}"#,
            )],
        ),
        (
            "althar/agents",
            "efforts",
            &[
                (r#"{"codex/luna":"low"}"#, r#"{"codex/luna":"high"}"#),
                (r#"{"codex/luna":null}"#, r#"{"codex/luna":"low"}"#),
                (r#"{"codex/luna":"low"}"#, r#"{"codex/luna":null}"#),
                ("{}", r#"{"codex/luna":"low"}"#),
            ],
            &[(r#"{"codex/luna":"high"}"#, r#"{"codex/luna":"low"}"#)],
        ),
        (
            "althar/agents",
            "turnedOff",
            &[(r#"{"codex":["luna"]}"#, r#"{"codex":[]}"#)],
            &[(r#"{"codex":[]}"#, r#"{"codex":["luna"]}"#)],
        ),
        (
            "althar/agents",
            "agentsOff",
            &[(r#"["codex"]"#, "[]")],
            &[("[]", r#"["codex"]"#)],
        ),
        (
            "althar/skills",
            "skills",
            &[(r#"{"a":false}"#, r#"{"a":true}"#)],
            &[(r#"{"a":true}"#, r#"{"a":false}"#)],
        ),
        (
            "althar/computers",
            "workersAtOnce",
            &[
                (r#"{"a":1}"#, r#"{"a":2}"#),
                (r#"{"a":1}"#, r#"{"a":null}"#),
            ],
            &[(r#"{"a":2}"#, r#"{"a":1}"#)],
        ),
        (
            "althar/this-mac",
            "agentsAtOnce",
            &[("null", "3"), ("1", "null"), ("1", "2")],
            &[("null", "2"), ("3", "null"), ("3", "1")],
        ),
        (
            "althar/this-mac",
            "folderWait",
            &[("\"never\"", "\"month\""), ("\"day\"", "\"smart\"")],
            &[("\"day\"", "\"week\""), ("\"smart\"", "\"never\"")],
        ),
        ("althar/this-mac", "automationsPaused", OFF, ON),
        ("althar/tasks", "end", FURTHER, NEARER),
        ("althar/tasks", "pushCommits", ON, OFF),
        ("althar/tasks", "postScreenshots", ON, OFF),
        ("althar/tasks", "resolveConflicts", ON, OFF),
        ("althar/tasks", "moveIssues", ON, OFF),
        (
            "althar/tasks",
            "afterMergeReview",
            LESS_REVIEWED,
            MORE_FOUND,
        ),
        ("althar/tasks", "usageLimit", MOVES, STAYS),
        ("althar/tasks", "rotateAccounts", ON, OFF),
        ("althar/tasks", "accountStrategy", SPREADS, FIRST),
        ("althar/tasks", "sendMidTurn", &[], NEVER),
        (
            "althar/tasks",
            "countdown",
            &[("25", "10")],
            &[("25", "60")],
        ),
        ("althar/tasks", "rounds", &[("3", "5"), ("3", "1")], &[]),
        (
            "althar/tasks",
            "roundsOut",
            &[("\"ask\"", "\"settled\"")],
            &[("\"settled\"", "\"ask\"")],
        ),
        ("althar/pull-requests", "postTeamReviews", ON, OFF),
        ("althar/pull-requests", "coAuthor", &[], OFF),
        ("althar/pull-requests", "reviewSeal", &[], OFF),
        ("althar/pull-requests", "reviewSealStyle", &[], NEVER),
        (
            "althar/pull-requests",
            "shipRoute",
            &[
                ("null", r#"{"review":true,"far":"merge"}"#),
                ("null", r#"{"review":true,"far":"ready"}"#),
                (
                    r#"{"review":true,"far":"push"}"#,
                    r#"{"review":true,"far":"ready"}"#,
                ),
                (r#"{"review":true,"far":"push"}"#, "null"),
                (
                    r#"{"review":true,"far":"push"}"#,
                    r#"{"review":false,"far":"push"}"#,
                ),
            ],
            &[
                ("null", r#"{"review":true,"far":"push"}"#),
                (r#"{"review":false,"far":"merge"}"#, "null"),
                (r#"{"review":true,"far":"ready"}"#, "null"),
            ],
        ),
    ];

    #[test]
    fn what_lets_agents_do_more_waits_and_what_lets_them_do_less_goes() {
        for (section, key, asked, made) in CASES {
            for (before, after) in *asked {
                let waits = waits(section, key, before, after);
                assert!(waits, "{section}.{key}: {before} to {after} went at once");
            }
            for (before, after) in *made {
                let waits = waits(section, key, before, after);
                assert!(!waits, "{section}.{key}: {before} to {after} waited");
            }
        }
    }

    /// Each setting is decided on above, and its section says that it waits where it may.
    #[test]
    fn every_setting_is_decided_on_and_says_when_it_waits() {
        for section in SECTIONS.iter() {
            for field in &section.fields {
                let case = CASES
                    .iter()
                    .find(|(of, key, ..)| (*of, *key) == (section.id, field.key));
                let Some((_, _, asked, _)) = case else {
                    panic!("{}.{} isn't decided on", section.id, field.key);
                };
                assert_eq!(field.asks.is_some(), !asked.is_empty(), "{}", field.key);
            }
        }
    }

    /// A kind that leaves one list for a stricter one is held as strictly, whichever list the change names.
    #[test]
    fn a_kind_is_held_by_the_strictest_list_it_is_on() {
        let rules = |never: &str, ask: &str, allow: &str| {
            let text = format!(
                r#"{{"never":{never},"alwaysAsk":{ask},"alwaysAllow":{allow},"commands":[]}}"#
            );
            Json::parse(&text).unwrap()
        };
        let waits = |before: &Json, after: &Json| {
            let moved = Moved {
                before,
                after,
                machine: 2,
                names: &two(),
            };
            let waits = widens(section_of("project/rules").unwrap(), &moved).into_iter();
            waits.map(|one| one.words).collect::<Vec<_>>()
        };
        let asked = rules("[]", r#"["deploy"]"#, "[]");
        assert!(waits(&asked, &rules(r#"["deploy"]"#, "[]", "[]")).is_empty());
        assert_eq!(
            waits(&asked, &rules("[]", "[]", r#"["deploy"]"#)),
            ["the rule deploy"]
        );
        // Allowed too, it is asked about all the same.
        assert!(waits(&asked, &rules("[]", r#"["deploy"]"#, r#"["deploy"]"#)).is_empty());
    }
}
