//! The commands and hosts a project's rules name, and what its allow rules let through.

use crate::context::{AllowRule, CommandRule, Decision, Kept, Match, Mode, ProjectRuleSet};
use crate::effort::Effort;
use crate::hosts::{hosts_in, meets_host};
use crate::js;
use crate::kinds::Line;
use crate::reader::{Trust, reader_words_reason};
use crate::request::PermissionRequest;
use crate::shell::{
    commands_in, line_readings, name_of, only_redirects, readings, without_quoted_heredocs,
};
use crate::system::System;

/// A piece of a pattern: what stands at one place of a line it is met by.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    /// This text.
    Text(String),
    /// Anything on one line: a `*` in a word.
    Any,
    /// A space and anything after it on one line, or nothing: a word that is only `*`.
    Words,
}

/// How a project's command rule says a command starts.
struct Pattern(Vec<Piece>);

impl Pattern {
    fn read(pattern: &str) -> Self {
        let mut pieces = Vec::new();
        for (index, part) in js::split_spaces(js::trim(pattern)).iter().enumerate() {
            if part == "*" {
                pieces.push(Piece::Words);
                continue;
            }
            for (at, text) in part.split('*').enumerate() {
                if at > 0 {
                    pieces.push(Piece::Any);
                }
                let space = if index > 0 && at == 0 { " " } else { "" };
                pieces.push(Piece::Text(format!("{space}{text}")));
            }
        }
        pieces.push(Piece::Words);
        Self(pieces)
    }

    /// Whether a whole line is one it says, read along every way it could be at once: `a*a*a*…` takes no longer than the
    /// line's length for each of its pieces.
    fn meets(&self, line: &str, effort: &Effort) -> bool {
        if !effort.spend((line.len() + 1).saturating_mul(self.0.len() + 1)) {
            return false;
        }
        // Where in the line what was read so far may end.
        let mut ends = vec![false; line.len() + 1];
        if let Some(start) = ends.first_mut() {
            *start = true;
        }
        for piece in &self.0 {
            ends = match piece {
                Piece::Text(text) => moved(&ends, line, text),
                Piece::Any => on(ends, line),
                Piece::Words => {
                    let after = on(moved(&ends, line, " "), line);
                    ends.iter()
                        .zip(after)
                        .map(|(before, after)| *before || after)
                        .collect()
                }
            };
        }
        ends.last().copied().unwrap_or_default()
    }
}

/// Every end, past a text that is there.
fn moved(ends: &[bool], line: &str, text: &str) -> Vec<bool> {
    let mut after = vec![false; ends.len()];
    for (at, end) in ends.iter().enumerate() {
        if *end
            && js::from(line, at).starts_with(text)
            && let Some(after) = after.get_mut(at + text.len())
        {
            *after = true;
        }
    }
    after
}

/// Every end, and every place after one on the same line.
fn on(mut ends: Vec<bool>, line: &str) -> Vec<bool> {
    let mut going = false;
    let mut breaks = false;
    for (at, end) in ends.iter_mut().enumerate() {
        going = *end || (going && !breaks);
        let next = js::char_at(line, at);
        // Within a character nothing ends, but what goes on goes past it.
        *end = going && (next.is_some() || at == line.len());
        if let Some(next) = next {
            breaks = js::ends_line(next);
        }
    }
    ends
}

/// Whether a command's words start as a project's pattern says: its words in order, `*` for anything. A program is matched
/// by its name, wherever it lives: `npm publish` matches `/usr/local/bin/npm publish --tag next`, not `npm publisher`.
pub fn matches_pattern(pattern: &str, words: &[String]) -> bool {
    let effort = Effort::default();
    Pattern::read(pattern).meets(&line_of(words), &effort)
}

fn line_of(words: &[String]) -> String {
    std::iter::once(name_of(js::word(words, 0)))
        .chain(js::rest(words, 1).iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether a line names a program as a word of its own, wherever it lives: `npm` in `$(npm …)`, not in `pnpm`.
fn names_program(text: &str, program: &str) -> bool {
    let apart = |c: char| js::is_space(c) || ";&|()`\"'".contains(c);
    // One may start within another: `a/a` in `a/a/a`.
    let mut from = 0;
    while let Some(found) = js::from(text, from).find(program) {
        let at = from + found;
        let before = js::slice(text, 0, at).chars().next_back();
        let after = js::char_at(text, at + program.len());
        let Some(first) = js::char_at(text, at).filter(|_| !program.is_empty()) else {
            return false;
        };
        if before.is_none_or(|c| apart(c) || c == '/' || c == '$') && after.is_none_or(apart) {
            return true;
        }
        from = at + first.len_utf8();
    }
    false
}

/// Whether a command starts as a rule's pattern says: as itself, or as what a package runner or interpreter runs for it.
pub(crate) fn starts_as(pattern: &str, words: &[String], effort: &Effort) -> bool {
    let pattern = Pattern::read(pattern);
    commands_in(words, effort)
        .iter()
        .any(|each| pattern.meets(&line_of(each), effort))
}

/// Of the rules a command meets, the one that holds: a Never before an Ask me, and an Ask me before an allow rule (ADR-097).
pub(crate) fn firmest(met: Vec<&CommandRule>) -> Option<&CommandRule> {
    let says = |decision| met.iter().find(|rule| rule.decision == decision);
    says(Decision::Never)
        .or_else(|| says(Decision::Ask))
        .or(met.first())
        .copied()
}

/// The project's command rule a command line meets that asks or refuses, a refusal before an ask: an exact rule by the
/// whole line; a rule by how a command starts by each command in it, read on its own, as a shell would run it, and as what
/// a package runner runs for it (`npx prisma …`). A line whose commands only show when it runs, that names a pattern's
/// program, meets that pattern.
pub(crate) fn command_rule<'a>(
    text: &str,
    rules: &'a [CommandRule],
    system: &System,
    effort: &Effort,
) -> Option<&'a CommandRule> {
    let rules: Vec<&CommandRule> = rules
        .iter()
        .filter(|rule| rule.decision != Decision::Allow)
        .collect();
    if rules.is_empty() {
        return None;
    }
    let lines = line_readings(text, system, effort);
    let opaque = lines.iter().any(|line| line.opaque);
    let runs: Vec<String> = lines
        .iter()
        .flat_map(|line| &line.commands)
        .flat_map(|words| readings(words))
        .flat_map(|words| commands_in(&words, effort))
        .map(|words| line_of(&words))
        .collect();
    let read = if opaque {
        without_quoted_heredocs(text, None, effort)
    } else {
        String::new()
    };
    let met = rules.into_iter().filter(|rule| {
        if rule.is_exact() {
            return js::trim(text) == rule.pattern;
        }
        let pattern = Pattern::read(&rule.pattern);
        let program = js::split_spaces(js::trim(&rule.pattern));
        runs.iter().any(|line| pattern.meets(line, effort))
            || (opaque && names_program(&read, js::word(&program, 0)))
    });
    firmest(met.collect())
}

/// The person's own host rule a command meets by a host it names.
pub(crate) fn host_rule<'a>(
    text: &str,
    rules: &'a [CommandRule],
    system: &System,
    effort: &Effort,
) -> Option<&'a CommandRule> {
    if rules.is_empty() {
        return None;
    }
    let hosts = hosts_in(text, system, effort);
    let met = rules
        .iter()
        .filter(|rule| meets_host(&rule.pattern, &hosts))
        .collect();
    firmest(met)
}

/// Whether the project has someone answer whatever goes beyond reads and the task's own files: the person (`ask`), or the
/// coordinator (`coordinator`), so an allow rule there lets through what would otherwise ask or be judged.
fn every_run_answered(project: &ProjectRuleSet) -> bool {
    matches!(project.mode, Mode::Ask | Mode::Coordinator)
}

/// The kinds, where each is one the project always allows; none otherwise.
fn by_kinds(kinds: &[Kept], project: &ProjectRuleSet) -> Option<Vec<AllowRule>> {
    if kinds.is_empty() {
        return None;
    }
    kinds
        .iter()
        .map(|each| {
            let kind = each.rule.filter(|kind| project.allow.contains(kind))?;
            Some(AllowRule::Kind { kind })
        })
        .collect()
}

/// The allow rules that cover what would make a request ask (ADR-018), or none where they don't cover all of it. A command
/// line is covered by an exact rule as a whole, or command by command: each that would ask starts as an allow rule says,
/// or is only of kinds the project always allows. A command that only changes folder or only looks rides along with the
/// rest, as reads do. A line whose commands only show when it runs is never covered: what it would run isn't known.
/// Anything else is covered by the kinds it is, every one of them always allowed.
pub(crate) fn allowed_by(
    request: &PermissionRequest,
    line: &Line<'_>,
    project: &ProjectRuleSet,
    found: &[Kept],
) -> Option<Vec<AllowRule>> {
    let effort = &line.places().asked.effort;
    let rules: Vec<&CommandRule> = project
        .commands
        .iter()
        .filter(|rule| rule.decision == Decision::Allow)
        .collect();
    if rules.is_empty() && project.allow.is_empty() {
        return None;
    }
    if !request.runs() {
        return by_kinds(found, project);
    }
    let text = request.network_host().unwrap_or_else(|| request.command());
    let read = line.each_command(&text);
    if read.opaque {
        return None;
    }
    let command = |pattern: &str, matches: Match| AllowRule::Command {
        pattern: pattern.to_owned(),
        matches,
    };
    let trimmed = js::trim(&text);
    if let Some(whole) = rules
        .iter()
        .find(|rule| rule.is_exact() && rule.pattern == trimmed)
    {
        return Some(vec![command(&whole.pattern, Match::Exact)]);
    }
    let answered = every_run_answered(project);
    let mut used = Vec::new();
    for each in &read.commands {
        // Changing folder, or where a shell's output goes, runs nothing: only what it writes outside counts.
        let bare = js::word(&each.words, 0) == "cd" || only_redirects(&each.words);
        // Under "Ask me", or where the coordinator decides, every command that runs something needs an answer; otherwise only what the rules can't tell.
        let asks = if answered {
            !bare || !each.kinds.is_empty()
        } else {
            each.kinds.iter().any(|kind| kind.rule.is_none())
        };
        if !asks {
            continue;
        }
        let rule = rules.iter().find(|rule| {
            !bare && !rule.is_exact() && starts_as(&rule.pattern, &each.words, effort)
        });
        // A rule covers how a command starts, never where its output goes: that is a write like any other.
        let output = if each.redirected.is_empty() {
            Some(Vec::new())
        } else {
            by_kinds(&each.redirected, project)
        };
        if let (Some(rule), Some(output)) = (rule, output) {
            used.push(command(&rule.pattern, Match::Prefix));
            used.extend(output);
            continue;
        }
        // One that only looks needs no rule of its own beside the rest.
        if answered && !bare && reader_words_reason(&each.words, Trust::None).is_none() {
            continue;
        }
        used.extend(by_kinds(&each.kinds, project)?);
    }
    // Each rule once, in the order it was met.
    let used = js::once(used);
    (!used.is_empty()).then_some(used)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn matches_as_a_pattern_says() {
        assert!(matches_pattern(
            "npm publish",
            &words("/usr/local/bin/npm publish --tag next")
        ));
        assert!(!matches_pattern("npm publish", &words("npm publisher")));
        assert!(matches_pattern("psql *", &words("psql")));
        assert!(matches_pattern("a*c d", &words("abéc d e")));
        assert!(!matches_pattern("a*c", &["a\nc".to_owned()]));
        assert!(!matches_pattern("a *", &["a".to_owned(), "b\n".to_owned()]));
    }

    #[test]
    fn takes_no_longer_for_a_pattern_of_many_stars() {
        let pattern = "a*".repeat(200);
        assert!(!matches_pattern(
            &pattern,
            &[format!("{}\n", "a".repeat(20_000))]
        ));
    }

    #[test]
    fn names_a_program_as_a_word_of_its_own() {
        assert!(names_program("x=$(npm run x)", "npm"));
        assert!(names_program("/bin/npm", "npm"));
        assert!(!names_program("pnpm run npmx", "npm"));
        assert!(names_program("a/a/a", "a/a"));
        assert!(!names_program("", ""));
    }
}
