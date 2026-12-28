//! The variables a trusted reader's line sets, and the line with what each may hold in its place.
//!
//! A trusted reader's line may set variables of its own and use them later in it (`for r in a b; do git -C "$r" status
//! -sb; done`, `n=$(…); sed -n "${n},+8p" f`), and work out arithmetic. What each variable may hold is read from what sets
//! it: a word as written, what a substitution prints (`OUTPUT`, `NAMES`, `NUMBER`), or, where what sets it may not have run,
//! whatever the environment holds too, as `OUTPUT`. The line is then read once for each value, with the value in place of
//! the variable, by every rule a line without variables meets: so a variable is never more than what it stands for written
//! out.

use std::collections::HashMap;

use super::names::{NAMES, NUMBER, OUTPUT, without_any_redirects};
use crate::effort::Effort;
use crate::js::{self, pattern::patterns};
use crate::shell::{SHELL_KEYWORDS, Separator, Words, split, without_quoted_heredocs};

patterns! {
    LOWER_CASE = new(r"^[a-z][a-z0-9_]*$");
    SHELL_OWN = new(r"^(zsh|zle|dis_)");
    /// A value written out that reads the same wherever it stands, unquoted or quoted: nothing in it the shell expands or splits.
    PLAIN_VALUE = new(r"^[\w@%+=:,./~-]*$");
    ARITHMETIC_STAND_IN = new(r"^\$\{ALTHAR_ARITH(\d+)\}$");
    ONE_VARIABLE = new(r"^\$\{?([a-z][a-z0-9_]*)\}?$");
    PLAIN_ARITHMETIC = new(r"^[\w\s+\-*/%<>=!&|^~?:,()]*$");
    COMPARES = new(r"[=!<>]=");
    COUNTS = new(r"\+\+|--");
    ARITHMETIC_NAMES = new(r"\b[0-9]\w*|[A-Za-z_]\w*");
    DIGITS = new(r"^\d+$");
}

/// zsh's own variables with lower-case names, which change what runs or what the shell does (`path=.` sets `PATH`): none a
/// line may set. Every variable either shell reads for itself otherwise has an upper-case name.
const ZSH_OWN: [&str; 50] = [
    "path",
    "fpath",
    "cdpath",
    "manpath",
    "mailpath",
    "module_path",
    "fignore",
    "psvar",
    "watch",
    "histchars",
    "prompt",
    "argv",
    "status",
    "pipestatus",
    "signals",
    "options",
    "parameters",
    "commands",
    "functions",
    "aliases",
    "galiases",
    "saliases",
    "builtins",
    "modules",
    "nameddirs",
    "userdirs",
    "usergroups",
    "reswords",
    "patchars",
    "widgets",
    "keymaps",
    "dirstack",
    "history",
    "historywords",
    "jobdirs",
    "jobstates",
    "jobtexts",
    "funcstack",
    "functrace",
    "funcfiletrace",
    "funcsourcetrace",
    "mapfile",
    "termcap",
    "terminfo",
    "errnos",
    "sysparams",
    "match",
    "mbegin",
    "mend",
    "reply",
];

/// How many ways a line may be read, one for each value its variables may hold, before Althar stops trying.
const MOST_VARIANTS: usize = 64;

/// Whether a line may set a variable of this name: a lower-case one that neither shell reads for itself.
fn settable(name: &str) -> bool {
    LOWER_CASE.test(name) && !ZSH_OWN.contains(&name) && !SHELL_OWN.test(name)
}

/// What a command of a trusted reader's line does to its variables, past the keywords before it.
pub(super) enum Sets {
    /// Nothing: it is only keywords.
    Keywords,
    /// `for name in …`; `words` none where it loops over the shell's own arguments.
    For { name: String, words: Option<Words> },
    /// `read -r name…`.
    Read { names: Vec<String> },
    /// `name=value…`, and nothing after.
    Assign { pairs: Vec<(String, String)> },
}

impl Sets {
    /// The variables it sets.
    fn names(&self) -> Vec<&str> {
        match self {
            Sets::Keywords => Vec::new(),
            Sets::For { name, .. } => vec![name],
            Sets::Read { names } => names.iter().map(String::as_str).collect(),
            Sets::Assign { pairs } => pairs.iter().map(|(name, _)| name.as_str()).collect(),
        }
    }
}

/// What a command, as words without its redirects, does to its variables: only keywords (`done`, `fi`), `for name in …`,
/// `read -r name…` (with an `IFS=` of its own), or setting variables and nothing else. Otherwise none: it runs something,
/// and is read as any command is.
pub(super) fn sets_of(bare: &[String]) -> Option<Sets> {
    // The keywords a command may start with, past which its words are what it runs: `do`, `then`, `while`, a closing `done`.
    let keywords = bare
        .iter()
        .take_while(|word| {
            SHELL_KEYWORDS.contains(&word.as_str()) || ["fi", "done", "}"].contains(&word.as_str())
        })
        .count();
    let rest = js::rest(bare, keywords);
    if rest.is_empty() {
        return Some(Sets::Keywords);
    }
    if js::word(rest, 0) == "for" {
        let name = js::word(rest, 1);
        let words = match rest.get(2) {
            None => None,
            Some(word) if word == "in" => Some(js::rest(rest, 3).to_vec()),
            Some(_) => return None,
        };
        return settable(name).then(|| Sets::For {
            name: name.to_owned(),
            words,
        });
    }
    let own = rest
        .iter()
        .take_while(|word| word.starts_with("IFS="))
        .count();
    if js::word(rest, own) == "read" {
        let args = js::rest(rest, own + 1);
        let names = if js::word(args, 0) == "-r" {
            js::rest(args, 1)
        } else {
            args
        };
        return (!names.is_empty() && names.iter().all(|name| settable(name))).then(|| {
            Sets::Read {
                names: names.to_vec(),
            }
        });
    }
    let pairs: Option<Vec<(String, String)>> = rest
        .iter()
        .map(|word| {
            word.split_once('=')
                .filter(|(name, _)| settable(name))
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
        })
        .collect();
    pairs.map(|pairs| Sets::Assign { pairs })
}

/// The commands that surely see a variable as it was set: after the first, to the last.
type Sure = Option<(usize, usize)>;

/// Where a variable is set: by which command, to what, and the commands after it that surely see it so.
struct Binding {
    name: String,
    at: usize,
    values: Vec<String>,
    sure: Sure,
}

/// `name` or `{name}` at the start of what follows a `$`: how long it is, and the name.
fn named(rest: &str) -> Option<(usize, &str)> {
    let braced = rest.strip_prefix('{');
    let inner = braced.unwrap_or(rest);
    let first = js::byte(inner, 0)?;
    if !first.is_ascii_alphabetic() && first != b'_' {
        return None;
    }
    let length = inner
        .bytes()
        .take_while(|c| js::is_word(char::from(*c)))
        .count();
    let name = js::slice(inner, 0, length);
    match braced {
        None => Some((length, name)),
        Some(_) => (js::byte(inner, length) == Some(b'}')).then_some((length + 2, name)),
    }
}

/// A `$name` or `${name}` the shell expands, outside single quotes.
struct Use<'a> {
    /// Where it is, in bytes.
    from: usize,
    to: usize,
    /// Where it starts, in UTF-16 units, as a command's start is counted.
    unit: usize,
    name: &'a str,
    /// Whether it is inside double quotes.
    quoted: bool,
}

/// Every variable a text expands, by name, outside single quotes and `$'…'`, with where it stands.
fn uses_in(text: &str) -> Vec<Use<'_>> {
    let mut uses = Vec::new();
    let mut quoted = false;
    let mut index = 0;
    let mut counted = (0, 0);
    while let Some(c) = js::char_at(text, index) {
        let after = index + c.len_utf8();
        match c {
            '\\' => {
                index = after + js::char_at(text, after).map_or(1, char::len_utf8);
                continue;
            }
            '\'' if !quoted => {
                index = js::find_from(text, '\'', after).map_or(text.len(), |close| close + 1);
                continue;
            }
            '$' if js::byte(text, after) == Some(b'\'') && !quoted => {
                let mut end = after + 1;
                while let Some(c) = js::char_at(text, end).filter(|c| *c != '\'') {
                    end += c.len_utf8();
                    if c == '\\' {
                        end += js::char_at(text, end).map_or(0, char::len_utf8);
                    }
                }
                index = end + 1;
                continue;
            }
            '"' => quoted = !quoted,
            '$' => {
                if let Some((length, name)) = named(js::from(text, after)) {
                    counted = (
                        index,
                        counted.1 + js::len(js::slice(text, counted.0, index)),
                    );
                    uses.push(Use {
                        from: index,
                        to: after + length,
                        unit: counted.1,
                        name,
                        quoted,
                    });
                    index = after + length;
                    continue;
                }
            }
            _ => {}
        }
        index = after;
    }
    uses
}

/// An expression with the names of its variables alone: `text.replace(/\$\{name\}|\$name/g, 'name')`.
fn plainly_named(expression: &str) -> String {
    let mut out = String::with_capacity(expression.len());
    let mut index = 0;
    while let Some(c) = js::char_at(expression, index) {
        index += c.len_utf8();
        match named(js::from(expression, index)).filter(|_| c == '$') {
            Some((length, name)) => {
                out.push_str(name);
                index += length;
            }
            None => out.push(c),
        }
    }
    out
}

/// What a line's variables may hold, command by command.
struct Holding<'a> {
    effort: &'a Effort,
    arithmetic: &'a [String],
    /// Each loop's first and last command, `for`, `while` or `until` to its `done`: what it runs again.
    loops: Vec<(usize, usize)>,
    /// The variables each command sets.
    set_by: Vec<Vec<String>>,
    bindings: Vec<Binding>,
}

impl Holding<'_> {
    /// Whether a loop that runs command `at` again sets the variable at or after it, so `at` may see that on the loop's next pass.
    fn carried(&self, name: &str, at: usize) -> bool {
        self.loops
            .iter()
            .filter(|(start, end)| *start <= at && at <= *end)
            .any(|(_, end)| {
                self.effort.spend(self.set_by.len());
                self.set_by
                    .iter()
                    .take(end + 1)
                    .skip(at)
                    .any(|names| names.iter().any(|each| each == name))
            })
    }

    /// What a variable may hold where command `at` reads it: none where nothing before it set it, so the environment's is.
    fn values_at(&self, name: &str, at: usize) -> Option<Vec<String>> {
        let seen: Vec<&Binding> = self
            .bindings
            .iter()
            .filter(|binding| binding.name == name && binding.at < at)
            .collect();
        let held: usize = seen.iter().map(|binding| binding.values.len()).sum();
        self.effort
            .spend(self.bindings.len() + held.saturating_mul(16));
        let mut values = js::once(seen.iter().flat_map(|binding| binding.values.iter()))
            .into_iter()
            .cloned()
            .collect::<Vec<_>>();
        let output = values.iter().any(|value| value == OUTPUT);
        // Set again later in a loop, it may hold anything on the next pass: what it holds there is read as what a command printed.
        if self.carried(name, at) {
            if !output {
                values.push(OUTPUT.to_owned());
            }
            return Some(values);
        }
        if seen.is_empty() {
            return None;
        }
        let sure = seen
            .iter()
            .any(|binding| binding.sure.is_some_and(|(from, to)| at > from && at <= to));
        if !sure && !output {
            values.push(OUTPUT.to_owned());
        }
        Some(values)
    }

    /// Whether a stand-in for the line's arithmetic works out a number, or why it doesn't; none for any other word, one
    /// spelled as a stand-in the line hasn't too.
    fn arithmetic_at(&self, word: &str, at: usize) -> Option<Result<(), String>> {
        let [_, number] = ARITHMETIC_STAND_IN.exec::<2>(word)?;
        let expression = self.arithmetic.get(number?.parse::<usize>().ok()?)?;
        Some(self.arithmetic_reason(expression, at))
    }

    /// Why arithmetic would run a command, set a variable or read what isn't known to be a number; nothing when it only works out a number.
    fn arithmetic_reason(&self, expression: &str, at: usize) -> Result<(), String> {
        self.effort.spend(expression.len());
        let plain = plainly_named(expression);
        if !PLAIN_ARITHMETIC.test(&plain) {
            return Err("This arithmetic, `$((…))`, holds more than numbers, variables and operators, and this role only reads.".to_owned());
        }
        if COMPARES.replace_all(&plain, "").contains('=') || COUNTS.test(&plain) {
            return Err("This arithmetic, `$((…))`, sets a variable, which changes what runs; work the number out without setting one, as this role only reads.".to_owned());
        }
        for name in ARITHMETIC_NAMES.all(&plain) {
            if name.starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            let numbers = self
                .values_at(name, at)
                .is_some_and(|values| values.iter().all(|value| DIGITS.test(value)));
            if !numbers {
                return Err(format!(
                    "Arithmetic, `$((…))`, works out what `{name}` holds as arithmetic too, which can run a command where it holds what a command printed, and Althar can't tell it holds a number. Keep only its digits as you set it (`n=$(… | grep -oE '[0-9]+')`), as this role only reads."
                ));
            }
        }
        Ok(())
    }

    /// What a word holds once the shell has expanded it, as `values_at` says it; or why that can't be told.
    fn values_of(&self, word: &str, at: usize) -> Result<Vec<String>, String> {
        let one = |value: &str| Ok(vec![value.to_owned()]);
        if let Some(worked) = self.arithmetic_at(word, at) {
            return worked.and_then(|()| one(NUMBER));
        }
        if word.contains("ALTHAR_ARITH") {
            return one(OUTPUT);
        }
        if word == NAMES {
            return one(NAMES);
        }
        let held = ONE_VARIABLE
            .exec::<2>(word)
            .and_then(|[_, name]| self.values_at(name?, at));
        if let Some(held) = held {
            return Ok(held);
        }
        one(if PLAIN_VALUE.test(word) { word } else { OUTPUT })
    }
}

/// Each loop's first and last command.
fn loops_of(bare: &[Words]) -> Vec<(usize, usize)> {
    let mut loops = Vec::new();
    let mut blocks: Vec<Option<usize>> = Vec::new();
    for (at, words) in bare.iter().enumerate() {
        for word in words {
            match word.as_str() {
                "for" => {
                    blocks.push(Some(at));
                    break;
                }
                "fi" | "done" | "}" => {
                    if let Some(start) = blocks.pop().flatten() {
                        loops.push((start, at));
                    }
                }
                "while" | "until" => blocks.push(Some(at)),
                "if" | "{" => blocks.push(None),
                word if SHELL_KEYWORDS.contains(&word) => {}
                _ => break,
            }
        }
    }
    loops
}

/// A `for`, `while`, `if` or group that is open, with the variables it set for its body, by their place among the bindings.
struct Open {
    is_while: bool,
    bound: Vec<usize>,
}

/// Reads what each command of a line sets.
fn bind(holding: &mut Holding<'_>, bare: &[Words], ends: &[Separator]) -> Result<(), String> {
    let mut open: Vec<Open> = Vec::new();
    for (at, words) in bare.iter().enumerate() {
        for word in words {
            match word.as_str() {
                "for" => break,
                "fi" | "done" | "}" => {
                    for bound in open.pop().map_or_else(Vec::new, |open| open.bound) {
                        if let Some(binding) = holding.bindings.get_mut(bound)
                            && let Some((_, to)) = &mut binding.sure
                        {
                            *to = at;
                        }
                    }
                }
                word @ ("if" | "while" | "until" | "{") => open.push(Open {
                    is_while: word == "while",
                    bound: Vec::new(),
                }),
                word if SHELL_KEYWORDS.contains(&word) => {}
                _ => break,
            }
        }
        // Set where it surely runs, for every command after: not in a block, after `&&` or `||`, or on a side of a pipe or in the background.
        let before = at
            .checked_sub(1)
            .and_then(|before| ends.get(before))
            .copied();
        let plain = open.is_empty()
            && matches!(
                before,
                None | Some(Separator::End | Separator::Then | Separator::Newline)
            )
            && !matches!(ends.get(at), Some(Separator::Pipe | Separator::Background));
        let after = plain.then_some((at, usize::MAX));
        match sets_of(words) {
            None | Some(Sets::Keywords) => {}
            Some(Sets::For { name, words }) => {
                let mut values = Vec::new();
                for word in words.unwrap_or_else(|| vec![OUTPUT.to_owned()]) {
                    values.extend(holding.values_of(&word, at)?);
                }
                if values.is_empty() {
                    values.push(OUTPUT.to_owned());
                }
                open.push(Open {
                    is_while: false,
                    bound: vec![holding.bindings.len()],
                });
                holding.bindings.push(Binding {
                    name,
                    at,
                    values,
                    sure: Some((at, usize::MAX)),
                });
            }
            Some(Sets::Read { names }) => {
                // What `while read` reads is surely set in the loop's body.
                let body = open
                    .last_mut()
                    .filter(|open| open.is_while && js::word(words, 0) == "while");
                let sure = if body.is_some() {
                    Some((at, usize::MAX))
                } else {
                    after
                };
                if let Some(body) = body {
                    let from = holding.bindings.len();
                    body.bound.extend(from..from + names.len());
                }
                holding
                    .bindings
                    .extend(names.into_iter().map(|name| Binding {
                        name,
                        at,
                        values: vec![OUTPUT.to_owned()],
                        sure,
                    }));
            }
            Some(Sets::Assign { pairs }) => {
                for (name, value) in pairs {
                    let values = holding.values_of(&value, at)?;
                    holding.bindings.push(Binding {
                        name,
                        at,
                        values,
                        sure: after,
                    });
                }
            }
        }
    }
    Ok(())
}

/// The uses of a variable that hold the same.
struct Alike<'a> {
    values: Vec<String>,
    uses: Vec<Use<'a>>,
}

/// A trusted reader's line, after `substitutions_in`, as many times over as its variables may hold different values, each
/// with the values in place of the variables it sets and its arithmetic worked out as `NUMBER`; or why it can't be read so.
/// A line that sets none, and works out nothing, is itself.
pub(super) fn variants_of(
    line: &str,
    arithmetic: &[String],
    effort: &Effort,
) -> Result<Vec<String>, String> {
    let text = without_quoted_heredocs(line, None, effort);
    let read = split(&text, effort);
    let bare: Vec<Words> = read
        .commands
        .iter()
        .zip(&read.operators)
        .map(|(words, operators)| without_any_redirects(words, operators))
        .collect();
    let mut holding = Holding {
        effort,
        arithmetic,
        loops: loops_of(&bare),
        set_by: bare
            .iter()
            .map(|words| {
                sets_of(words).map_or_else(Vec::new, |sets| {
                    sets.names().into_iter().map(str::to_owned).collect()
                })
            })
            .collect(),
        bindings: Vec::new(),
    };
    bind(&mut holding, &bare, &read.ends)?;
    let mut groups: Vec<Alike<'_>> = Vec::new();
    let mut known: HashMap<(&str, Vec<String>), usize> = HashMap::new();
    for found in uses_in(&text) {
        // The last command that starts at or before it; before the first, nothing is set yet.
        let at = read
            .starts
            .partition_point(|start| *start <= found.unit)
            .saturating_sub(1);
        let values = match holding.arithmetic_at(&format!("${{{}}}", found.name), at) {
            Some(worked) => {
                worked?;
                vec![NUMBER.to_owned()]
            }
            None => {
                let held = settable(found.name).then(|| holding.values_at(found.name, at));
                let Some(values) = held.flatten() else {
                    continue;
                };
                values
            }
        };
        let group = *known
            .entry((found.name, values.clone()))
            .or_insert_with(|| {
                groups.push(Alike {
                    values,
                    uses: Vec::new(),
                });
                groups.len() - 1
            });
        if let Some(group) = groups.get_mut(group) {
            group.uses.push(found);
        }
    }
    let unread = || {
        Err("Althar can't tell what this `$((…))` works out, and this role only reads.".to_owned())
    };
    // What a quoted heredoc holds is text, read as no arithmetic.
    if holding.bindings.is_empty() && groups.is_empty() {
        return if text.contains("ALTHAR_ARITH") {
            unread()
        } else {
            Ok(vec![line.to_owned()])
        };
    }
    let count = groups.iter().fold(1_usize, |count, group| {
        count.saturating_mul(group.values.len())
    });
    if count > MOST_VARIANTS {
        return Err("This line's variables may hold more values than Althar reads through; run it in parts, as this role only reads.".to_owned());
    }
    let mut chosen: Vec<Vec<(&Use<'_>, &str)>> = vec![Vec::new()];
    for group in &groups {
        chosen = chosen
            .iter()
            .flat_map(|chosen| {
                group.values.iter().map(move |value| {
                    let uses = group.uses.iter().map(|each| (each, value.as_str()));
                    chosen.iter().copied().chain(uses).collect()
                })
            })
            .collect();
    }
    let variants: Vec<String> = chosen
        .into_iter()
        .map(|chosen| written_out(&text, chosen, effort))
        .collect();
    // Every arithmetic is read above, wherever it stands; one left would be worked out unread.
    if variants
        .iter()
        .any(|variant| variant.contains("ALTHAR_ARITH"))
    {
        return unread();
    }
    Ok(variants)
}

/// A text with a value in place of each use of a variable.
fn written_out(text: &str, mut chosen: Vec<(&Use<'_>, &str)>, effort: &Effort) -> String {
    chosen.sort_by_key(|(found, _)| found.from);
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (found, value) in chosen {
        if !effort.spend(value.len() + 1) {
            break;
        }
        out.push_str(js::slice(text, from, found.from));
        // What a command printed stands unquoted, so it is read as words the shell expands, as a substitution's is.
        if found.quoted && value.starts_with('$') {
            out.extend(["\"", value, "\""]);
        } else {
            out.push_str(value);
        }
        from = found.to;
    }
    out.push_str(js::from(text, from));
    out
}
