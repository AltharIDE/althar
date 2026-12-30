//! A change to a setting, said in plain words (ADR-097; packages/runtime/src/coordinator/tools/settingWords.ts). Lists and
//! objects are diffed, never printed: what a line says is what moved, `Added force-push to Never` or `Turned on Kimi K3.1 Pro
//! in OpenCode`, with real names. A setting may say its own words (the agents' models do); every other is said by the generic
//! diff here. The same words go on the thread's line, in the answer to the agent that made the change and, through the card,
//! in Settings.
//!
//! A line that says what was done cuts a long value short ([`Room::Cut`]); one on a card that asks the person says all of it
//! ([`Room::Whole`]), with what can't be seen written out, as their yes is to those words.

use std::fmt::Write as _;

use althar_kit::js;
use althar_record::json::Json;

/// The names a setting's ids go by on screen.
pub trait Names {
    /// An agent, by its id: Codex, OpenCode.
    fn agent(&self, agent_id: &str) -> String;
    /// A model of an agent, by its id: GPT-6 Luna, Kimi K3.1 Pro.
    fn model(&self, agent_id: &str, model: &str) -> String;
    /// The accounts there are of an agent, by their ids.
    fn accounts(&self, agent_id: &str) -> &[String];
}

/// How much of a value a line says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// Its start, where it runs long.
    Cut,
    /// All of it, nothing in it unseen.
    Whole,
}

/// How a setting's values are read as they are diffed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Diffed {
    /// The value given replaces what was there, so a key it leaves out is taken out.
    pub whole: bool,
    /// Its lists go by their order, as commands run one after another: a card says one that moved.
    pub ordered: bool,
    /// What a word of its stands for, and none (`NULL`), where a card's reader couldn't tell: none is every account, not none
    /// of them.
    pub means: Means,
}

/// Words a setting keeps, each with what it stands for.
pub type Means = &'static [(&'static str, &'static str)];

/// The word none goes by in [`Means`].
pub const NULL: &str = "null";

impl Diffed {
    fn meant(self, word: &str) -> Option<&'static str> {
        let found = self.means.iter().find(|(one, _)| *one == word);
        found.map(|(_, meant)| *meant)
    }

    /// A value as a line says it, a card's in what it stands for.
    pub fn words(self, value: Option<&Json>, room: Room) -> String {
        let meant = match value {
            _ if room == Room::Cut => None,
            None | Some(Json::Null) => self.meant(NULL),
            Some(Json::Text(word)) => self.meant(word),
            _ => None,
        };
        meant.map_or_else(|| in_words(value, room), str::to_owned)
    }

    /// How what is under a key of its is diffed. In a map given whole, a none there is only that.
    fn under(self, before: Option<&Json>, after: Option<&Json>) -> Self {
        let is_said = [before, after].contains(&Some(&Json::Null));
        match self.whole && is_said {
            true => Self { means: &[], ..self },
            false => self,
        }
    }
}

/// The longest a value is let run in a line that cuts it, so one long word never fills it.
const LONGEST: usize = 60;

/// What a person can't see, or that moves what they see: controls, line breaks, and the format characters that hide or turn
/// text around.
fn unseen(character: char) -> bool {
    character.is_control()
        || matches!(character,
            '\u{ad}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
            | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
        || (character != ' ' && character.is_whitespace())
}

impl Room {
    fn of(self, text: String) -> String {
        match self {
            Self::Cut if js::length(&text) > LONGEST => {
                format!("{}…", js::slice_to(&text, LONGEST - 1))
            }
            Self::Whole if text.chars().any(unseen) => {
                let mut shown = String::with_capacity(text.len() + 8);
                for character in text.chars() {
                    match unseen(character) {
                        // Writing to a text can't fail.
                        true => drop(write!(shown, "\\u{{{:x}}}", u32::from(character))),
                        false => shown.push(character),
                    }
                }
                shown
            }
            _ => text,
        }
    }
}

/// A value as a line says it: on or off, none, a list's items, an object's pairs, or as it is; never as JSON.
pub fn in_words(value: Option<&Json>, room: Room) -> String {
    room.of(words_of(value))
}

fn words_of(value: Option<&Json>) -> String {
    match value {
        None | Some(Json::Null) => "none".to_owned(),
        Some(Json::Bool(true)) => "on".to_owned(),
        Some(Json::Bool(false)) => "off".to_owned(),
        Some(Json::Text(text)) => text.clone(),
        Some(number @ Json::Number(_)) => number.text(),
        Some(Json::List(items)) if items.is_empty() => "none".to_owned(),
        Some(Json::List(items)) => {
            let items: Vec<_> = items.iter().map(|one| item_words(one, None)).collect();
            items.join(", ")
        }
        Some(Json::Fields(fields)) if fields.is_empty() => "none".to_owned(),
        Some(Json::Fields(fields)) => {
            let pair = |(key, one): &(String, Json)| format!("{key}: {}", words_of(Some(one)));
            fields.iter().map(pair).collect::<Vec<_>>().join(", ")
        }
    }
}

/// One item of a list: a name as it is, a command rule as its scope and what it decides (an exact rule holds for that command
/// alone, any other for every command that starts with its pattern, so moving between them reads as a change), any other
/// object by its values. Shown in a line, only a rule's pattern is cut short, never its scope or its decision, which tell one
/// rule from another.
fn item_words(item: &Json, shown: Option<Room>) -> String {
    if let (Some(pattern), Some(decision)) = (item.text_of("pattern"), item.text_of("decision")) {
        let pattern = pattern.to_owned();
        let pattern = shown.map_or(pattern.clone(), |room| room.of(pattern));
        return match item.text_of("match") {
            Some("exact") => format!("the command {pattern}, exactly ({decision})"),
            _ => format!("commands starting with {pattern} ({decision})"),
        };
    }
    let words = match item {
        Json::Fields(fields) => {
            let values = fields.iter().map(|(_, value)| words_of(Some(value)));
            values.collect::<Vec<_>>().join(" ")
        }
        item => words_of(Some(item)),
    };
    shown.map_or(words.clone(), |room| room.of(words))
}

fn is_none(value: Option<&Json>) -> bool {
    matches!(value, None | Some(Json::Null))
}

fn items(value: Option<&Json>) -> &[Json] {
    match value {
        Some(Json::List(items)) => items,
        _ => &[],
    }
}

fn fields(value: Option<&Json>) -> &[(String, Json)] {
    value.and_then(Json::fields).unwrap_or_default()
}

/// What changed between two values of one setting, in words, a line for each thing: an item added to or taken out of a list, a
/// key of an object that moved (down to what it holds), or a plain value's before and after. A map given
/// `whole` takes out the keys it leaves out; otherwise it names only the keys it changes, and the rest stay. A map set to none takes out every key it had, and one that was none puts each in.
pub fn changes_of(
    label: &str,
    before: Option<&Json>,
    after: Option<&Json>,
    diffed: Diffed,
    room: Room,
) -> Vec<String> {
    let as_none = |value: Option<&Json>| value.unwrap_or(&Json::Null).text();
    if as_none(before) == as_none(after) {
        return Vec::new();
    }
    let line = || {
        let (before, after) = (diffed.words(before, room), diffed.words(after, room));
        vec![format!("{label}: {before} → {after}")]
    };
    // Where none stands for something, a card never says it as what is taken out: every account let in isn't one removed.
    let means_none = room == Room::Whole && diffed.meant(NULL).is_some();
    let holds_more = matches!(after, Some(Json::List(_) | Json::Fields(_)));
    if means_none && is_none(before) && holds_more {
        // Each thing now there on a line of its own.
        let means = &[];
        let was = diffed.words(before, room);
        let mut lines = vec![format!("{label}: no longer {was}")];
        let now = Diffed { means, ..diffed };
        lines.extend(changes_of(label, before, after, now, room));
        return lines;
    }
    if means_none && is_none(before) != is_none(after) {
        return line();
    }
    let is_list = |value: Option<&Json>| matches!(value, Some(Json::List(_)));
    let is_map = |value: Option<&Json>| matches!(value, Some(Json::Fields(_)));
    if is_list(before) || is_list(after) {
        let lists = |value| is_list(value) || is_none(value);
        if lists(before) && lists(after) {
            let ordered = diffed.ordered && room == Room::Whole;
            return list_changes(label, items(before), items(after), room, ordered);
        }
    } else if [before, after]
        .into_iter()
        .all(|value| is_map(value) || is_none(value))
    {
        let (was, now) = (fields(before), fields(after));
        let of = |all: &'_ [(String, Json)], key: &str| {
            let found = all.iter().find(|(name, _)| name == key);
            found.map(|(_, value)| value.clone())
        };
        // None replaces the whole of what was there; a map given whole does too.
        let gone = was
            .iter()
            .filter(|(key, _)| (diffed.whole || is_none(after)) && of(now, key).is_none());
        return (now.iter().chain(gone))
            .flat_map(|(key, _)| {
                let label = format!("{label} › {}", seen(key.clone(), room));
                let (was, now) = (of(was, key), of(now, key));
                let (was, now) = (was.as_ref(), now.as_ref());
                changes_of(&label, was, now, diffed.under(was, now), room)
            })
            .collect();
    }
    line()
}

/// Words an agent wrote, as a card shows them: whole, with what can't be seen in them written out.
pub fn shown(words: &str) -> String {
    Room::Whole.of(words.to_owned())
}

/// Words that aren't cut in any line, as a name or a key: as they are, but where nothing may go unseen.
fn seen(words: String, room: Room) -> String {
    match room {
        Room::Cut => words,
        Room::Whole => room.of(words),
    }
}

fn list_changes(label: &str, was: &[Json], now: &[Json], room: Room, ordered: bool) -> Vec<String> {
    let worded =
        |items: &[Json]| -> Vec<String> { items.iter().map(|one| item_words(one, None)).collect() };
    let (was_words, now_words) = (worded(was), worded(now));
    let added = (now.iter().zip(&now_words))
        .filter(|(_, words)| !was_words.contains(words))
        .map(|(one, _)| format!("Added {} to {label}", item_words(one, Some(room))));
    let removed = (was.iter().zip(&was_words))
        .filter(|(_, words)| !now_words.contains(words))
        .map(|(one, _)| format!("Removed {} from {label}", item_words(one, Some(room))));
    let mut lines: Vec<String> = added.chain(removed).collect();
    if !ordered {
        return lines;
    }
    // What stays may stand in another order, or twice, or after what is new.
    let staying = |words: &[String], other: &[String]| -> Vec<String> {
        let stays = words.iter().filter(|one| other.contains(one));
        stays.cloned().collect()
    };
    let moved = staying(&was_words, &now_words) != staying(&now_words, &was_words)
        || now_words.iter().enumerate().any(|(at, one)| {
            !was_words.contains(one)
                && now_words[at + 1..]
                    .iter()
                    .any(|later| was_words.contains(later))
        });
    if moved {
        let list = Json::List(now.to_vec());
        lines.push(format!(
            "{label}, in order: {}",
            in_words(Some(&list), room)
        ));
    }
    lines
}

fn listed(value: Option<&Json>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for one in items(value) {
        let one = match one {
            Json::Text(text) => text.clone(),
            one => one.text(),
        };
        if !all.contains(&one) {
            all.push(one);
        }
    }
    all
}

/// Those of `these` that aren't among `others`.
fn but<'a>(these: &'a [String], others: &'a [String]) -> impl Iterator<Item = &'a String> {
    these.iter().filter(|one| !others.contains(one))
}

/// The words an agent's models are told in: Turned on GPT-6 Luna in Codex.
pub fn models_turned_off(
    before: Option<&Json>,
    after: Option<&Json>,
    names: &dyn Names,
    room: Room,
) -> Vec<String> {
    let each = |(agent_id, now): &(String, Json)| {
        let was = listed(before.and_then(|before| before.get(agent_id)));
        let now = listed(Some(now));
        let agent = names.agent(agent_id);
        let said = |turned: &str, model: &String| {
            seen(
                format!(
                    "Turned {turned} {} in {agent}",
                    names.model(agent_id, model)
                ),
                room,
            )
        };
        let off = but(&now, &was).map(|model| said("off", model));
        let on = but(&was, &now).map(|model| said("on", model));
        off.chain(on).collect::<Vec<_>>()
    };
    fields(after).iter().flat_map(each).collect()
}

/// The agents turned off as a whole, as a list of their ids: Turned OpenCode off; Turned Codex on.
pub fn agents_turned_off(
    before: Option<&Json>,
    after: Option<&Json>,
    names: &dyn Names,
    room: Room,
) -> Vec<String> {
    let (was, now) = (listed(before), listed(after));
    let off = but(&now, &was).map(|agent| seen(format!("Turned {} off", names.agent(agent)), room));
    let on = but(&was, &now).map(|agent| seen(format!("Turned {} on", names.agent(agent)), room));
    off.chain(on).collect()
}

/// The agents whose accounts a change says something else of, each with its list as it was and as it is.
fn accounts_moved(
    before: Option<&Json>,
    after: Option<&Json>,
) -> Vec<(String, Vec<String>, Vec<String>)> {
    let mut found: Vec<(String, Vec<String>, Vec<String>)> = Vec::new();
    for (agent_id, _) in fields(after).iter().chain(fields(before)) {
        let of = |side: Option<&Json>| side.and_then(|side| side.get(agent_id)).cloned();
        let (was, now) = (of(before), of(after));
        let as_none = |value: &Option<Json>| value.as_ref().unwrap_or(&Json::Null).text();
        if as_none(&was) == as_none(&now) || found.iter().any(|(met, ..)| met == agent_id) {
            continue;
        }
        let ids = |side: Option<Json>| {
            let ids = items(side.as_ref()).iter();
            ids.map(|one| words_of(Some(one))).collect::<Vec<_>>()
        };
        found.push((agent_id.clone(), ids(was), ids(now)));
    }
    found
}

/// Whether an agent's work runs on every account it has: a list that names none that is there lets in all of them.
fn every_account(agent_id: &str, only: &[String], names: &dyn Names) -> bool {
    let there = names.accounts(agent_id);
    !only.iter().any(|id| there.contains(id))
}

/// Whether a change to the accounts work runs on leaves an agent with none that is there, which lets in every one.
pub fn lets_in_every_account(
    before: Option<&Json>,
    after: Option<&Json>,
    names: &dyn Names,
) -> bool {
    let moved = accounts_moved(before, after);
    let mut each = moved.iter();
    each.any(|(agent_id, _, now)| every_account(agent_id, now, names))
}

/// Whether one lets an agent's work run on an account it didn't.
pub fn lets_in_an_account(before: Option<&Json>, after: Option<&Json>, names: &dyn Names) -> bool {
    let more = |(agent_id, was, now): &(String, Vec<String>, Vec<String>)| {
        !every_account(agent_id, was, names) && now.iter().any(|id| !was.contains(id))
    };
    lets_in_every_account(before, after, names) || accounts_moved(before, after).iter().any(more)
}

/// The accounts an agent's work runs on, by agent: what a list lets in, not only what it holds. One that names no account
/// that is there says every account, as that is what it comes to.
pub fn only_accounts(
    label: &str,
    before: Option<&Json>,
    after: Option<&Json>,
    names: &dyn Names,
    room: Room,
) -> Vec<String> {
    let said = |(agent_id, was, now): (String, Vec<String>, Vec<String>)| {
        let label = format!("{label} › {}", seen(agent_id.clone(), room));
        let every = |only: &[String]| every_account(&agent_id, only, names);
        let list = |only: &[String]| Json::from(only.to_vec());
        let words = |only: &[String]| match (every(only), only.is_empty()) {
            (false, _) => in_words(Some(&list(only)), room),
            (true, true) => "every account".to_owned(),
            (true, false) => {
                let gone = in_words(Some(&list(only)), room);
                format!("every account, as {gone} isn’t there")
            }
        };
        let (from, to) = (words(&was), words(&now));
        if from == to {
            return vec![format!("{label}: {to}")];
        }
        if every(&was) || every(&now) {
            return vec![format!("{label}: {from} → {to}")];
        }
        let (was, now) = (list(&was), list(&now));
        changes_of(&label, Some(&was), Some(&now), Diffed::default(), room)
    };
    let moved = accounts_moved(before, after).into_iter();
    moved.flat_map(said).collect()
}

/// Default efforts, by "agent/model": Default effort for Claude Opus 5.5: high → xhigh.
pub fn default_efforts(
    before: Option<&Json>,
    after: Option<&Json>,
    names: &dyn Names,
    room: Room,
) -> Vec<String> {
    let each = |(key, effort): &(String, Json)| {
        let was = before.and_then(|before| before.get(key));
        if was.unwrap_or(&Json::Null) == effort {
            return None;
        }
        let model = match key.split_once('/') {
            Some((agent, model)) if !agent.is_empty() => names.model(agent, model),
            _ => key.clone(),
        };
        let own = Diffed {
            means: &[(NULL, "the agent’s own")],
            ..Diffed::default()
        };
        let (was, now) = (own.words(was, room), own.words(Some(effort), room));
        let model = seen(model, room);
        Some(format!("Default effort for {model}: {was} → {now}"))
    };
    fields(after).iter().filter_map(each).collect()
}

/// A change's lines for the agent that made it: the first few, then how many more, so a hundred models never run on.
pub fn said(lines: &[String]) -> String {
    const MOST: usize = 8;
    match lines.get(..MOST) {
        Some(first) if lines.len() > MOST => {
            format!("{}; and {} more", first.join("; "), lines.len() - MOST)
        }
        _ => lines.join("; "),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use serde_json::Value;

    use super::*;

    struct Named;

    impl Names for Named {
        fn agent(&self, agent_id: &str) -> String {
            format!("Agent {agent_id}")
        }

        fn model(&self, agent_id: &str, model: &str) -> String {
            format!("{agent_id} {model}")
        }

        fn accounts(&self, _: &str) -> &[String] {
            static THERE: LazyLock<Vec<String>> =
                LazyLock::new(|| ["a", "b"].map(str::to_owned).to_vec());
            &THERE
        }
    }

    fn json(text: &str) -> Json {
        Json::parse(text).unwrap()
    }

    /// Every change of packages/runtime/tests/coordinator/tools/settingWordsVectors.test.ts in the TypeScript's words.
    #[test]
    fn a_change_is_said_as_the_typescript_says_it() {
        let cases = include_str!("../../tests/vectors/settingWords.json");
        let cases: Vec<Value> = serde_json::from_str(cases).unwrap();
        assert!(cases.len() > 700);
        for case in &cases {
            let given = |key: &str| case["input"].get(key).cloned().map(Json::from);
            let (before, after) = (given("before"), given("after"));
            let (before, after) = (before.as_ref(), after.as_ref());
            let diffed = Diffed {
                whole: case["input"]["whole"] == true,
                ..Diffed::default()
            };
            let said: Value = match case["input"]["of"].as_str().unwrap() {
                "changes" => changes_of("Setting", before, after, diffed, Room::Cut).into(),
                "value" => in_words(after, Room::Cut).into(),
                "models" => models_turned_off(before, after, &Named, Room::Cut).into(),
                "agents" => agents_turned_off(before, after, &Named, Room::Cut).into(),
                "efforts" => default_efforts(before, after, &Named, Room::Cut).into(),
                "accounts" => {
                    let every = lets_in_every_account(before, after, &Named);
                    assert_eq!(case["input"]["every"], every, "{}", case["name"]);
                    only_accounts("Setting", before, after, &Named, Room::Cut).into()
                }
                "seen" => {
                    let Some(Json::Text(text)) = after else {
                        panic!("{}", case["name"]);
                    };
                    shown(text).into()
                }
                _ => said(&listed(after)).into(),
            };
            assert_eq!(said, case["output"], "{}", case["name"]);
        }
    }

    #[test]
    fn a_card_says_all_of_it_with_nothing_unseen() {
        let long = format!("[\"{}\"]", "y".repeat(200));
        let lines = |before: &str, after: &str, ordered: bool| {
            let diffed = Diffed {
                ordered,
                ..Diffed::default()
            };
            changes_of(
                "Setup",
                Some(&json(before)),
                Some(&json(after)),
                diffed,
                Room::Whole,
            )
        };
        let whole = format!("Added {} to Setup", "y".repeat(200));
        assert_eq!(lines("[]", &long, false), [whole]);
        // What turns the text around, or hides a line, is written out.
        let hidden = "[\"make\\u202e; rm\\nx\"]";
        assert_eq!(
            lines("[]", hidden, false),
            ["Added make\\u{202e}; rm\\u{a}x to Setup"]
        );
        // Commands run in their order, so one that only moved is said.
        assert_eq!(
            lines("[\"a\", \"b\"]", "[\"b\", \"a\"]", true),
            ["Setup, in order: b, a"]
        );
        assert_eq!(
            lines("[\"a\"]", "[\"b\", \"a\"]", true),
            ["Added b to Setup", "Setup, in order: b, a"]
        );
        assert_eq!(
            lines("[\"a\"]", "[\"a\", \"b\"]", true),
            ["Added b to Setup"]
        );
    }

    /// What a card says of each section's own setting, as the person reads it.
    #[test]
    fn a_card_says_what_none_and_a_settings_own_words_stand_for() {
        let says = |section: &str, key: &str, before: &str, after: &str| {
            let section = super::super::sections::section_of(section).unwrap();
            let field = section.field(key).unwrap();
            let (before, after) = (json(before), json(after));
            let (before, after) = (Some(&before), Some(&after));
            match field.say {
                Some(say) => say(before, after, &Named, Room::Whole),
                None => changes_of("It", before, after, field.diffed(), Room::Whole),
            }
        };
        assert_eq!(
            says("project/tasks", "end", "\"here\"", "\"none\""),
            ["It: kept on this computer, nothing pushed → its branch pushed, with no pull request"]
        );
        let accounts =
            |before: &str, after: &str| says("project/tasks", "onlyAccounts", before, after);
        assert_eq!(
            accounts(r#"{"codex":["a"]}"#, "null"),
            ["Accounts its work runs on › codex: a → every account"]
        );
        assert_eq!(
            accounts(r#"{"codex":["a"],"grok":["b"]}"#, r#"{"grok":["b"]}"#),
            ["Accounts its work runs on › codex: a → every account"]
        );
        assert_eq!(
            accounts(r#"{"codex":["a"]}"#, r#"{"codex":["gone"]}"#),
            ["Accounts its work runs on › codex: a → every account, as gone isn’t there"]
        );
        assert_eq!(
            accounts(r#"{"codex":["a","b"]}"#, r#"{"codex":["b"]}"#),
            ["Removed a from Accounts its work runs on › codex"]
        );
        assert_eq!(
            says(
                "project/running",
                "setup",
                r#"{"app":{"copy":[],"commands":["make"]}}"#,
                r#"{"app":null}"#
            ),
            ["It › app: copy: none, commands: make → what Althar works out"]
        );
        assert_eq!(
            says(
                "project/running",
                "setup",
                r#"{"app":null}"#,
                r#"{"app":{"copy":[],"commands":["make","a, b"]}}"#
            ),
            [
                "It › app: no longer what Althar works out",
                "Added make to It › app › commands",
                "Added a, b to It › app › commands",
            ]
        );
        assert_eq!(
            says("althar/this-mac", "agentsAtOnce", "2", "null"),
            ["It: 2 → what Althar works out"]
        );
        assert_eq!(
            says(
                "althar/agents",
                "efforts",
                r#"{"codex/luna":"low"}"#,
                r#"{"codex/luna":null}"#
            ),
            ["Default effort for codex luna: low → the agent’s own"]
        );
        // A tracker's whole place, whose own none is only that.
        assert_eq!(
            says(
                "project/code",
                "tracker",
                r#"{"connectionId":"a","container":{"id":"b","name":"B"}}"#,
                r#"{"connectionId":"a","container":null}"#
            ),
            [
                "It › container › id: b → none",
                "It › container › name: B → none"
            ]
        );
    }
}
