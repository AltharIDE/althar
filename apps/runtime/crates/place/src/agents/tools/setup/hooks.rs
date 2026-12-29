//! What is wrong with a hook's matcher, where Althar can tell.

use althar_agents::json::fields;
use althar_agents::servers::CLAUDE_NAMES;
use althar_kit::js::{self, patterns};
use serde_json::Value;

use super::and_list;

/// Why, and whether the hook still runs for some tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatcherProblem {
    pub why: String,
    pub runs: bool,
}

patterns! {
    NAMES = new(r"^[A-Za-z0-9_|]+$");
}

/// Edits between two words, a swap of two letters side by side counted as one.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    // The rows for the letters up to the one before last, up to the last, and up to this one.
    let mut twice: Vec<usize> = Vec::new();
    let mut before: Vec<usize> = (0..=b.len()).collect();
    let at = |row: &[usize], at: usize| row.get(at).copied().unwrap_or(usize::MAX / 2);
    for (i, letter) in a.iter().enumerate() {
        let mut row = vec![i + 1];
        for (j, other) in b.iter().enumerate() {
            let cost = usize::from(letter != other);
            let mut least = (at(&before, j + 1) + 1)
                .min(at(&row, j) + 1)
                .min(at(&before, j) + cost);
            let swapped =
                i > 0 && j > 0 && a.get(i - 1) == Some(other) && b.get(j - 1) == Some(letter);
            if swapped {
                least = least.min(at(&twice, j - 1) + 1);
            }
            row.push(least);
        }
        twice = std::mem::replace(&mut before, row);
    }
    at(&before, b.len())
}

/// The tool a name that matches none was most likely meant to be: the same in other letters, or a slip of two letters or
/// fewer.
fn meant(name: &str) -> Option<&'static str> {
    let mut tools = CLAUDE_NAMES.tools.iter().map(String::as_str);
    let same = tools.clone().find(|tool| tool.eq_ignore_ascii_case(name));
    same.or_else(|| {
        let near = |tool: &&str| name.len() >= 4 && distance(tool, name) <= 2;
        tools.find(near)
    })
}

/// What is wrong with a hook's matcher: a tool's name that is a slip of one Claude Code has (`Bashh`, `bash`), or a pattern
/// that can't be read. A matcher of several names is read as a whole: it never runs only where every name is such a slip,
/// and otherwise still runs for the rest. A name close to none may be a tool Althar doesn't know, and a pattern matches what
/// it matches: neither is judged.
pub fn matcher_problem(matcher: &str) -> Option<MatcherProblem> {
    let matcher = js::trim(matcher);
    if matcher.is_empty() || matcher == "*" {
        return None;
    }
    if !NAMES.test(matcher) {
        return regress::Regex::new(matcher)
            .is_err()
            .then(|| MatcherProblem {
                why: format!(
                    "Its matcher “{matcher}” can’t be read as a pattern, so it never runs."
                ),
                runs: false,
            });
    }
    let names: Vec<&str> = matcher.split('|').filter(|name| !name.is_empty()).collect();
    let slips = names.iter().filter_map(|name| {
        let known = CLAUDE_NAMES.tools.iter().any(|tool| tool == name);
        if known || name.starts_with("mcp__") {
            return None;
        }
        Some((*name, meant(name)?))
    });
    let slips: Vec<(&str, &str)> = slips.collect();
    if slips.is_empty() {
        return None;
    }
    let one = slips.len() == 1;
    let listed = |words: Vec<&str>| {
        let words: Vec<String> = words.iter().map(|word| format!("“{word}”")).collect();
        and_list(&words)
    };
    let meant = listed(slips.iter().map(|(_, tool)| *tool).collect());
    let calls = format!(
        "Claude Code calls {} {meant}",
        if one { "it" } else { "them" }
    );
    if slips.len() == names.len() {
        return Some(MatcherProblem {
            why: format!("Its matcher “{matcher}” matches no tool, so it never runs. {calls}."),
            runs: false,
        });
    }
    let which = listed(slips.iter().map(|(name, _)| *name).collect());
    let matches = if one { "matches" } else { "match" };
    Some(MatcherProblem {
        why: format!(
            "{which} in its matcher “{matcher}” {matches} no tool: {calls}. It still runs for the rest."
        ),
        runs: true,
    })
}

/// The hooks of a settings file whose matchers never match, or match less than they name: each named by where it is in the
/// file (`hooks.PreToolUse[2]`), so none is cut from another's words.
pub(super) fn hook_problems(settings: &Value) -> Vec<(String, MatcherProblem)> {
    let hooks = fields(settings.get("hooks"));
    let mut found = Vec::new();
    for event in &CLAUDE_NAMES.tool_hook_events {
        let entries = hooks.and_then(|hooks| hooks.get(event)?.as_array());
        for (at, entry) in entries.into_iter().flatten().enumerate() {
            let matcher = entry.get("matcher").and_then(Value::as_str);
            if let Some(problem) = matcher.and_then(matcher_problem) {
                found.push((format!("hooks.{event}[{at}]"), problem));
            }
        }
    }
    found
}
