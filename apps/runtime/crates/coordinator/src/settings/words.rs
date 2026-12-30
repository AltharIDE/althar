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
}

/// Each id as it is.
pub struct PlainNames;

impl Names for PlainNames {
    fn agent(&self, agent_id: &str) -> String {
        agent_id.to_owned()
    }

    fn model(&self, _: &str, model: &str) -> String {
        model.to_owned()
    }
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
                changes_of(
                    &label,
                    of(was, key).as_ref(),
                    of(now, key).as_ref(),
                    diffed,
                    room,
                )
            })
            .collect();
    }
    let (before, after) = (in_words(before, room), in_words(after, room));
    vec![format!("{label}: {before} → {after}")]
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

/// Default efforts, by "agent/model": Default effort for Claude Opus 5.5: high → xhigh.
pub fn default_efforts(
    before: Option<&Json>,
    after: Option<&Json>,
    names: &dyn Names,
    room: Room,
) -> Vec<String> {
    let each = |(key, effort): &(String, Json)| {
        let was = before.and_then(|before| before.get(key));
        let effort = Some(effort);
        if was.unwrap_or(&Json::Null) == effort.unwrap_or(&Json::Null) {
            return None;
        }
        let model = match key.split_once('/') {
            Some((agent, model)) if !agent.is_empty() => names.model(agent, model),
            _ => key.clone(),
        };
        let (was, now) = (in_words(was, room), in_words(effort, room));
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
