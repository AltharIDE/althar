//! The setup other tools keep for a repository's new worktrees, read from the person's checkout
//! (packages/runtime/src/workspace/elsewhere/setups.ts), as each tool's own code reads it:
//!
//! - Conductor: `conductor.json`'s `scripts.setup`, or `.conductor/settings.toml`'s `[scripts] setup`; its files to copy in,
//!   `.worktreeinclude`.
//! - Orca: `orca.yaml`'s `scripts.setup`, a string, usually a `|` block.
//! - T3 Code: `t3.json`'s `scripts`, those with `runOnWorktreeCreate`.
//! - Paradev: `.paradev/config.toml` (or `.superset/`), `[install]` then `[setup]`, each `run` a string or a list, in `cwd`
//!   where it says; the older `config.json`'s `setup` list.
//! - Cursor: `.cursor/worktrees.json`'s `setup-worktree-unix` or `setup-worktree`, a list of commands or a script's path.
//!
//! Each becomes what Althar records for a repository: the commands it runs in a new worktree, one after another, and the files
//! it copies in from the checkout. A tool's scripts read where the checkout is from variables it sets (`$CONDUCTOR_ROOT_PATH`
//! and the like): a command that uses one has it set first, so it runs as it did there. Only the setup's own files are read,
//! never run.

use std::path::Path;

use althar_agents::servers::parse_jsonc;
use althar_domain::OtherTool;
use althar_kit::js::{Pattern, length, patterns, trim};
use althar_record::json::Json;

use super::reading::{is_true, list, record};

patterns! {
    SCRIPTS = new(r"^scripts:\s*(#.*)?$");
    KEYED = new(r"^(\s+)([A-Za-z_-]+):\s*(.*)$");
    COMMENT = new(r"\s+#.*$");
    BLOCK = new(r"^([|>])[+-]?$");
    CONTINUED = new(r"\\\n\s*");
    ESCAPED = new(r#"\\(["\\nt])"#);
    BASIC = new(r#"^"((?:[^"\\\n]|\\.)*)""#);
    LITERAL = new(r"^'([^'\n]*)'");
    BLANK = new(r"^(?:\s|#[^\n]*)+");
    TABLE = by_lines(r"^\[");
    GLOB = new(r"[*?[]");
    SPACE = new(r"\s");
    SCRIPT = new(r"\.(sh|bash|zsh)$");
}

/// A setup another tool keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundSetup {
    pub tool: OtherTool,
    /// The file it came from, inside the repository.
    pub file: String,
    pub commands: Vec<String>,
    pub copy: Vec<String>,
}

/// A setup file longer than this isn't a setup.
const LONGEST: usize = 256 * 1024;

fn read(path: &Path) -> Option<String> {
    let body = String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned();
    // As Node's `utf8` takes a byte-order mark: kept, as the readers below find it.
    (length(&body) <= LONGEST).then_some(body)
}

fn trimmed(command: &str) -> Option<String> {
    let command = trim(command);
    (!command.is_empty()).then(|| command.to_owned())
}

fn commands_of(value: Option<&Json>) -> Vec<String> {
    let text = |one: &Json| match one {
        Json::Text(command) => trimmed(command),
        _ => None,
    };
    match value {
        Some(Json::List(all)) => all.iter().filter_map(text).collect(),
        Some(one) => text(one).into_iter().collect(),
        None => Vec::new(),
    }
}

/// A string as a shell reads it once, in single quotes.
fn quoted(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// What a tool's variable says of where a command runs.
#[derive(Clone, Copy)]
enum Says {
    Root,
    /// The folder the command runs in, so it is `$PWD` when it runs.
    Worktree,
    Name,
    Branch,
}

/// Each tool's variables for where the checkout and the worktree are, as its scripts read them.
fn variables(tool: OtherTool) -> &'static [(&'static str, Says)] {
    match tool {
        OtherTool::Conductor => &[
            ("CONDUCTOR_ROOT_PATH", Says::Root),
            ("CONDUCTOR_WORKSPACE_PATH", Says::Worktree),
            ("CONDUCTOR_WORKSPACE_NAME", Says::Name),
            ("CONDUCTOR_DEFAULT_BRANCH", Says::Branch),
        ],
        OtherTool::Orca => &[
            ("ORCA_ROOT_PATH", Says::Root),
            ("ORCA_WORKTREE_PATH", Says::Worktree),
            ("ORCA_WORKSPACE_NAME", Says::Name),
            ("CONDUCTOR_ROOT_PATH", Says::Root),
            ("CONDUCTOR_WORKSPACE_PATH", Says::Worktree),
            ("CONDUCTOR_WORKSPACE_NAME", Says::Name),
        ],
        OtherTool::TThreeCode => &[
            ("T3CODE_PROJECT_ROOT", Says::Root),
            ("T3CODE_WORKTREE_PATH", Says::Worktree),
        ],
        OtherTool::Paradev => &[
            ("SUPERSET_ROOT_PATH", Says::Root),
            ("SUPERSET_WORKSPACE_PATH", Says::Worktree),
            ("SUPERSET_WORKSPACE_NAME", Says::Name),
        ],
        OtherTool::Cursor => &[("ROOT_WORKTREE_PATH", Says::Root)],
        OtherTool::Codex | OtherTool::ClaudeCode | OtherTool::Hand => &[],
    }
}

/// Whether a command reads a variable: `$NAME` or `${NAME`, and not one whose name only starts so.
fn reads(command: &str, name: &str) -> bool {
    command.split('$').skip(1).any(|after| {
        let after = after.strip_prefix('{').unwrap_or(after);
        after.strip_prefix(name).is_some_and(|rest| {
            !rest.starts_with(|next: char| next.is_ascii_alphanumeric() || next == '_')
        })
    })
}

/// A command, with the tool's variables it reads set first: the checkout's place, as it was where it ran before.
pub fn with_places(tool: OtherTool, command: &str, root: &str, default_branch: &str) -> String {
    let used = variables(tool)
        .iter()
        .filter(|(name, _)| reads(command, name));
    let set: Vec<String> = used
        .map(|(name, says)| {
            let value = match says {
                Says::Root => quoted(root),
                Says::Worktree => r#""$PWD""#.to_owned(),
                Says::Name => r#""$(basename "$PWD")""#.to_owned(),
                Says::Branch => quoted(default_branch),
            };
            format!("{name}={value}")
        })
        .collect();
    if set.is_empty() {
        command.to_owned()
    } else {
        format!("export {}\n{command}", set.join(" "))
    }
}

/// How far in a line starts, in UTF-16 units.
fn depth_of(line: &str) -> usize {
    let start = line.trim_start_matches(althar_kit::js::is_space);
    length(line) - length(start)
}

fn is_blank(line: &str) -> bool {
    trim(line).is_empty()
}

/// The value of `scripts.<key>` in a YAML file such as `orca.yaml`: a plain or quoted scalar, or a `|` or `>` block. Only that
/// shape is read: anything else is no setup, never a guess.
pub fn yaml_script(body: &str, key: &str) -> Option<String> {
    let body = body.replace("\r\n", "\n");
    let lines: Vec<&str> = body.split('\n').collect();
    let top = lines.iter().position(|line| SCRIPTS.test(line))?;
    for (at, line) in lines.iter().enumerate().skip(top + 1) {
        if is_blank(line) || trim(line).starts_with('#') {
            continue;
        }
        // Back at the top level: `scripts` is over.
        if !line.starts_with(althar_kit::js::is_space) {
            return None;
        }
        let Some([_, Some(indent), Some(named), rest]) = KEYED.exec::<4>(line) else {
            continue;
        };
        if named != key {
            continue;
        }
        let rest = COMMENT.replace_all(rest.unwrap_or_default(), "");
        let rest = trim(&rest);
        let Some([_, Some(style)]) = BLOCK.exec::<2>(rest) else {
            return scalar(rest);
        };
        let indent = length(indent);
        let ends = |line: &&&str| is_blank(line) || depth_of(line) > indent;
        let taken: Vec<&str> = lines[at + 1..].iter().take_while(ends).copied().collect();
        let depths = taken.iter().filter(|line| !is_blank(line));
        let depth = depths.map(|line| depth_of(line)).min().unwrap_or_default();
        let inside = |line: &&str| -> String { line.chars().skip(depth).collect() };
        let taken: Vec<String> = taken.iter().map(inside).collect();
        return trimmed(&taken.join(if style == ">" { " " } else { "\n" }));
    }
    None
}

fn scalar(rest: &str) -> Option<String> {
    let between = |quote: char| {
        let inner = rest.strip_prefix(quote)?.strip_suffix(quote)?;
        Some(inner)
    };
    if let Some(single) = between('\'') {
        return Some(single.replace("''", "'"));
    }
    if between('"').is_some() {
        // One written with an escape only YAML has isn't read: never a guess.
        return trimmed(&serde_json::from_str::<String>(rest).ok()?);
    }
    (!rest.is_empty()).then(|| rest.to_owned())
}

/// What stands after the blanks and comments a text starts with.
fn past_blanks(text: &str) -> &str {
    let to = BLANK.find(text).map_or(0, |(_, to)| to);
    &text[to..]
}

/// A TOML string or list of strings, as a setup's `run` is written: basic, literal and multi-line strings; with what stands
/// after it.
fn toml_value(source: &str) -> Option<(Json, &str)> {
    let text = source.trim_start_matches(althar_kit::js::is_space);
    for (open, raw) in [("\"\"\"", false), ("'''", true)] {
        if let Some(after) = text.strip_prefix(open) {
            let end = after.find(open)?;
            let inner = &after[..end];
            let inner = inner.strip_prefix('\n').unwrap_or(inner);
            let value = if raw {
                inner.to_owned()
            } else {
                let joined = CONTINUED.replace_all(inner, "");
                ESCAPED.replace_each::<2>(&joined, |[_, escaped]| {
                    match escaped.unwrap_or_default() {
                        "n" => "\n",
                        "t" => "\t",
                        plain => plain,
                    }
                    .to_owned()
                })
            };
            return Some((Json::Text(value), &after[end + 3..]));
        }
    }
    if text.starts_with('"') {
        let [Some(whole)] = BASIC.exec::<1>(text)? else {
            return None;
        };
        let value = serde_json::from_str::<String>(whole).ok()?;
        return Some((Json::Text(value), &text[whole.len()..]));
    }
    if text.starts_with('\'') {
        let [Some(whole), inner] = LITERAL.exec::<2>(text)? else {
            return None;
        };
        let value = Json::from(inner.unwrap_or_default());
        return Some((value, &text[whole.len()..]));
    }
    let mut rest = text.strip_prefix('[')?;
    let mut values = Vec::new();
    loop {
        rest = past_blanks(rest);
        if let Some(rest) = rest.strip_prefix(']') {
            return Some((Json::List(values), rest));
        }
        let (value, after) = toml_value(rest)?;
        values.push(value);
        rest = past_blanks(after);
        match rest.strip_prefix(',') {
            Some(more) => rest = more,
            None if rest.starts_with(']') => {}
            None => return None,
        }
    }
}

/// A key's value in one table of a TOML file (`[setup]`'s `run`), where it is a string or a list of them.
pub fn toml_key(body: &str, table: &str, key: &str) -> Option<Json> {
    let text = body.replace("\r\n", "\n");
    let header = format!(r"^\[\s*{table}\s*\]\s*(#.*)?(\n|$)");
    let (_, from) = Pattern::by_lines(&header).find(&text)?;
    let after = &text[from..];
    let to = TABLE.find(after).map_or(after.len(), |(at, _)| at);
    let section = &after[..to];
    let (_, from) = Pattern::by_lines(&format!(r"^\s*{key}\s*=\s*")).find(section)?;
    toml_value(&section[from..]).map(|(value, _)| value)
}

/// An object in a file of JSON with comments; none of one that isn't JSON after all.
fn json(body: Option<String>) -> Option<Json> {
    let read = Json::from(parse_jsonc(&body?)?);
    record(Some(&read)).cloned()
}

/// What lines of a `.worktreeinclude` name, as files or folders to copy in: patterns aren't followed, only plain names.
fn includes(body: Option<String>) -> Vec<String> {
    let body = body.unwrap_or_default();
    let named = |line: &str| {
        let line = trim(line);
        let is_plain = !line.is_empty() && !line.starts_with(['#', '!']) && !GLOB.test(line);
        is_plain.then(|| line.to_owned())
    };
    body.split('\n').filter_map(named).collect()
}

/// The setups found in a repository, as they are read one tool after another.
struct Reading<'a> {
    root: &'a Path,
    default_branch: &'a str,
    found: Vec<FoundSetup>,
}

impl Reading<'_> {
    fn read(&self, path: &str) -> Option<String> {
        read(
            &path
                .split('/')
                .fold(self.root.to_owned(), |at, part| at.join(part)),
        )
    }

    fn add(&mut self, tool: OtherTool, file: &str, commands: &[String], copy: &[String]) {
        if commands.is_empty() {
            return;
        }
        let root = self.root.to_string_lossy();
        let placed = |command: &String| with_places(tool, command, &root, self.default_branch);
        self.found.push(FoundSetup {
            tool,
            file: file.to_owned(),
            commands: commands.iter().map(placed).collect(),
            copy: copy.to_vec(),
        });
    }

    fn conductor(&mut self) {
        let kept = json(self.read("conductor.json"));
        let include = includes(self.read(".worktreeinclude"));
        let scripts = kept.as_ref().and_then(|kept| record(kept.get("scripts")));
        let setup = scripts.and_then(|scripts| scripts.get("setup")).cloned();
        let setup = setup.filter(|setup| *setup != Json::Null);
        let setup = setup.or_else(|| {
            let toml = self.read(".conductor/settings.toml")?;
            toml_key(&toml, "scripts", "setup")
        });
        let file = match kept {
            Some(_) => "conductor.json",
            None => ".conductor/settings.toml",
        };
        let commands = commands_of(setup.as_ref());
        self.add(OtherTool::Conductor, file, &commands, &include);
    }

    fn orca(&mut self) {
        let setup = self
            .read("orca.yaml")
            .and_then(|body| yaml_script(&body, "setup"));
        let commands = commands_of(setup.map(Json::Text).as_ref());
        self.add(OtherTool::Orca, "orca.yaml", &commands, &[]);
    }

    fn t3(&mut self) {
        let kept = json(self.read("t3.json"));
        let scripts = list(kept.as_ref().and_then(|kept| kept.get("scripts")));
        let runs = scripts
            .iter()
            .filter(|script| is_true(script.get("runOnWorktreeCreate")));
        let commands: Vec<String> = runs
            .flat_map(|script| commands_of(script.get("command")))
            .collect();
        self.add(OtherTool::TThreeCode, "t3.json", &commands, &[]);
    }

    fn paradev(&mut self) {
        for folder in [".paradev", ".superset"] {
            let named = format!("{folder}/config.toml");
            if let Some(toml) = self.read(&named) {
                let run = |table: &str| commands_of(toml_key(&toml, table, "run").as_ref());
                let mut commands = run("install");
                commands.extend(run("setup"));
                let cwd = toml_key(&toml, "setup", "cwd");
                let cwd = cwd.or_else(|| toml_key(&toml, "install", "cwd"));
                if let Some(Json::Text(cwd)) = cwd {
                    let cwd = trim(&cwd);
                    if !matches!(cwd, "" | ".") {
                        for command in &mut commands {
                            *command = format!("cd {} && {command}", quoted(cwd));
                        }
                    }
                }
                self.add(OtherTool::Paradev, &named, &commands, &[]);
                return;
            }
            let named = format!("{folder}/config.json");
            if let Some(kept) = json(self.read(&named)) {
                let commands = commands_of(kept.get("setup"));
                self.add(OtherTool::Paradev, &named, &commands, &[]);
                return;
            }
        }
    }

    fn cursor(&mut self) {
        let Some(kept) = json(self.read(".cursor/worktrees.json")) else {
            return;
        };
        let either = [kept.get("setup-worktree-unix"), kept.get("setup-worktree")];
        let setup = either.into_iter().flatten().find(|one| **one != Json::Null);
        // A script's path, as Cursor takes one, runs from the checkout it is in.
        let script = match setup {
            Some(Json::Text(path)) => Some(trim(path)),
            _ => None,
        };
        let commands = match script.filter(|path| !SPACE.test(path) && SCRIPT.test(path)) {
            Some(path) => {
                let at = althar_git::resolve(&self.root.join(".cursor"), format!("./{path}"));
                vec![format!("bash {}", quoted(&at.to_string_lossy()))]
            }
            None => commands_of(setup),
        };
        self.add(OtherTool::Cursor, ".cursor/worktrees.json", &commands, &[]);
    }
}

/// The setups other tools keep in the repository checked out at `root`, each as Althar would record it. It waits on the disk.
pub fn setups_in(root: &Path, default_branch: &str) -> Vec<FoundSetup> {
    let mut reading = Reading {
        root,
        default_branch,
        found: Vec::new(),
    };
    reading.conductor();
    reading.orca();
    reading.t3();
    reading.paradev();
    reading.cursor();
    reading.found
}
