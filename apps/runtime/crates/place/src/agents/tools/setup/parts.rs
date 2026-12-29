//! The parts of the person's setup that don't load, read from their files with what the agents last said of them.

use std::path::{Path, PathBuf};

use althar_agents::json::{fields, parse};
use althar_agents::paths::join;
use althar_agents::servers::{SyncedAgent, toml_problem};
use althar_agents::system::Computer;
use althar_wire::generated::SetupPartKind;
use serde_json::Value;

use super::files::{
    HEAD, Read, WHOLE, markdown_in, named, read, real_of, skills_in, unchanged_since, unopened,
};
use super::front::{Front, definition_problem, head_front};
use super::hooks::hook_problems;
use super::plugins::{REFUSED, plugin_problem};
use super::{
    ASK_EVERY, ClaudeHeard, CodexHeard, KEPT_FOR, Part, SettingsError, SetupRecord, fresh, one_line,
};
use crate::agents::tools::found::enabled_plugins;

const CLAUDE: &str = "Claude Code";
const CODEX: &str = "Codex";

const IGNORED: &str = "Its frontmatter can’t be read, so Claude Code ignores what it sets.";

/// The parts found so far, of one agent's setup.
struct Found<'a> {
    theirs: &'a Computer,
    agent: SyncedAgent,
    now: &'a str,
    parts: Vec<Part>,
}

impl Found<'_> {
    /// One that Althar read, by its file's own name.
    fn read(&mut self, kind: SetupPartKind, path: &Path, why: String, loads: bool) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.named(kind, path, why, loads, &name);
    }

    fn named(&mut self, kind: SetupPartKind, path: &Path, why: String, loads: bool, name: &str) {
        self.add(kind, path, why, (None, self.now), name);
        if let Some(part) = self.parts.last_mut() {
            part.loads = loads;
        }
    }

    /// One the agent itself said doesn't load, when it did.
    fn said(&mut self, kind: SetupPartKind, path: &Path, why: String, at: &str) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.add(kind, path, why, (Some(self.agent), at), &name);
    }

    fn add(
        &mut self,
        kind: SetupPartKind,
        path: &Path,
        why: String,
        (by, at): (Option<SyncedAgent>, &str),
        name: &str,
    ) {
        let file = path.to_string_lossy().into_owned();
        self.parts.push(Part {
            agent: self.agent,
            kind,
            name: name.to_owned(),
            r#where: named(self.theirs, &file),
            why,
            loads: false,
            by,
            at: at.to_owned(),
            file,
        });
    }
}

/// Where an agent keeps its settings: where its variable says, else its folder of the home.
fn home_of(theirs: &Computer, variable: &str, folder: &str) -> PathBuf {
    match theirs.env.said(variable) {
        Some(home) => home.into(),
        None => join(theirs.system, &[&theirs.home, folder]).into(),
    }
}

/// Claude Code's parts that don't load: by what it said where that still stands, else by Althar's own reading.
fn claude_parts(theirs: &Computer, heard: Option<&ClaudeHeard>, now: &str) -> Vec<Part> {
    let home = home_of(theirs, "CLAUDE_CONFIG_DIR", ".claude");
    let mut found = Found {
        theirs,
        agent: SyncedAgent::Claude,
        now,
        parts: Vec::new(),
    };
    let settings = found.settings(&home.join("settings.json"), heard);
    found.agents(&home, heard);
    // Its commands, output styles and skills load without frontmatter they can't read: what it sets is ignored.
    let folders = [
        (SetupPartKind::Command, "commands", true),
        (SetupPartKind::OutputStyle, "output-styles", false),
    ];
    for (kind, folder, deep) in folders {
        for file in markdown_in(&home.join(folder), deep) {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            found.ignored(kind.clone(), &file, &name);
        }
    }
    for (name, file) in skills_in(&home.join("skills")) {
        found.ignored(SetupPartKind::Skill, &file, &name);
    }
    // Its plugins that are on: a manifest that keeps one from loading, or a field of it from counting.
    let settings = settings.unwrap_or_default();
    for (name, at) in fields(Some(&settings)).map_or(Vec::new(), |on| enabled_plugins(on, &home)) {
        let manifest = Path::new(&at).join(".claude-plugin").join("plugin.json");
        let (why, loads) = match read(&manifest, WHOLE) {
            Read::Failed(why) => (
                format!("Its plugin.json can’t be opened ({why}), {REFUSED}"),
                false,
            ),
            Read::Text { text, cut: false } => match plugin_problem(&text) {
                Some(problem) => (problem.why, problem.loads),
                None => continue,
            },
            _ => continue,
        };
        found.named(SetupPartKind::Plugin, &manifest, why, loads, &name);
    }
    found.parts
}

impl Found<'_> {
    /// Claude Code's settings: what it skipped, in its words, else whether Althar can open the file, and whether it is
    /// JSON. Gives them where they are read whole, for its plugins.
    fn settings(&mut self, path: &Path, heard: Option<&ClaudeHeard>) -> Option<Value> {
        let settings = read(path, WHOLE);
        if matches!(settings, Read::Missing) {
            return None;
        }
        let kind = SetupPartKind::Settings;
        let heard =
            heard.filter(|heard| heard.errors.is_some() && unchanged_since(path, &heard.at));
        let mut skipped = false;
        if let Some(heard) = heard {
            let file = real_of(path);
            let its = |one: &&SettingsError| real_of(Path::new(&one.file)) == file;
            let errors = heard.errors.iter().flatten().filter(its);
            let words = errors.map(|one| match &*one.path {
                "" => one.message.clone(),
                path => format!("{path}: {}", one.message),
            });
            let words: Vec<String> = words.collect();
            if !words.is_empty() {
                let words = words.join(" ");
                let why = one_line(&format!("Claude Code skips the whole file: {words}"));
                self.said(kind.clone(), path, why, &heard.at);
                skipped = true;
            }
        }
        let text = match settings {
            Read::Failed(why) => {
                if !skipped {
                    self.read(kind, path, unopened(&why, CLAUDE), false);
                }
                return None;
            }
            // Too long to parse here: neither it nor its hooks and plugins are judged.
            Read::Text { text, cut: false } => text,
            Read::Text { .. } | Read::Missing => return None,
        };
        let Ok(settings) = parse(&text) else {
            if !skipped {
                let why = "It isn’t valid JSON, so Claude Code skips the whole file.";
                self.read(kind, path, why.to_owned(), false);
            }
            return None;
        };
        if skipped {
            return None;
        }
        for (name, problem) in hook_problems(&settings) {
            let why = one_line(&problem.why);
            self.named(SetupPartKind::Hook, path, why, problem.runs, &name);
        }
        Some(settings)
    }

    /// Claude Code's agents: those it didn't load, where it said which it did; else those whose frontmatter it can't take.
    fn agents(&mut self, home: &Path, heard: Option<&ClaudeHeard>) {
        let kind = || SetupPartKind::Agent;
        for file in markdown_in(&home.join("agents"), false) {
            let (text, cut) = match read(&file, HEAD) {
                Read::Missing => continue,
                Read::Failed(why) => {
                    self.read(kind(), &file, unopened(&why, CLAUDE), false);
                    continue;
                }
                Read::Text { text, cut } => (text, cut),
            };
            let Some(front) = head_front(&text, cut) else {
                continue;
            };
            let problem = definition_problem(&front, CLAUDE);
            let heard = heard.and_then(|heard| Some((heard.agents.as_ref()?, &heard.at)));
            let Some((loaded, at)) = heard.filter(|(_, at)| unchanged_since(&file, at)) else {
                if let Some(problem) = problem {
                    self.read(kind(), &file, problem, false);
                }
                continue;
            };
            let name = front.said("name");
            if !name.is_empty() && loaded.iter().any(|one| one == name) {
                continue;
            }
            match problem {
                Some(problem) => {
                    self.read(kind(), &file, problem, false);
                    if let Some(part) = self.parts.last_mut() {
                        part.at.clone_from(at);
                    }
                }
                None => self.said(kind(), &file, "Claude Code leaves it out.".to_owned(), at),
            }
        }
    }

    /// A file Claude Code loads without frontmatter it can't read, where that is so, or one it can't open.
    fn ignored(&mut self, kind: SetupPartKind, file: &Path, name: &str) {
        match read(file, HEAD) {
            Read::Failed(why) => self.named(kind, file, unopened(&why, CLAUDE), false, name),
            Read::Text { text, cut } => {
                if matches!(head_front(&text, cut), Some(Front::Unreadable)) {
                    self.named(kind, file, IGNORED.to_owned(), true, name);
                }
            }
            Read::Missing => {}
        }
    }

    /// Codex's `config.toml`.
    fn config(&mut self, path: &Path, heard: Option<&CodexHeard>) {
        let kind = SetupPartKind::Config;
        let config = read(path, WHOLE);
        // What Codex warned of this file, where it was asked: by the file it named, as Althar sees it or as named.
        let file = real_of(path);
        let warned = heard.into_iter().flat_map(|heard| &heard.config);
        let warned = warned.filter(|one| {
            let named = Path::new(&one.path);
            named == path || real_of(named) == file
        });
        let warned: Vec<&str> = warned.map(|one| one.words.as_str()).collect();
        let said = |heard: &CodexHeard| (one_line(&warned.join(" ")), heard.at.clone());
        if matches!(config, Read::Missing) {
            // In the Flatpak Codex runs on the device, whose config.toml Althar may not see: its warning stands while it is
            // of the last ask, a few minutes at most, as there is no file here to tell whether it changed since.
            let recent = heard.filter(|heard| fresh(&heard.at, self.now, ASK_EVERY));
            if let Some((words, at)) = recent.filter(|_| !warned.is_empty()).map(said) {
                self.said(kind, path, words, &at);
            }
            return;
        }
        let asked = heard.filter(|heard| unchanged_since(path, &heard.at));
        if let Some((words, at)) = asked.filter(|_| !warned.is_empty()).map(said) {
            self.said(kind, path, words, &at);
            return;
        }
        match config {
            // A file Althar can't open says so, whatever Codex said before: a change of who may read it leaves its time as
            // it was.
            Read::Failed(why) => self.read(kind, path, unopened(&why, CODEX), false),
            // Codex was asked since it last changed and warned of nothing: its word stands over Althar's reading.
            Read::Text { text, cut: false } if asked.is_none() => {
                if let Some(problem) = toml_problem(&text) {
                    let why = format!("Codex can’t read it, so it uses its defaults: {problem}");
                    self.read(kind, path, one_line(&why), false);
                }
            }
            _ => {}
        }
    }

    /// One of Codex's skills.
    fn codex_skill(&mut self, name: &str, path: &Path, file: &Path, heard: Option<&CodexHeard>) {
        let kind = SetupPartKind::Skill;
        let said = heard.and_then(|heard| Some((heard.skills.as_ref()?, &heard.at)));
        let said = said.filter(|(_, at)| unchanged_since(path, at));
        if let Some((skills, at)) = said {
            let error = skills
                .iter()
                .find(|one| real_of(Path::new(&one.path)) == file);
            if let Some(error) = error {
                let why = one_line(&format!("Codex leaves it out: {}", error.message));
                self.add(kind, path, why, (Some(self.agent), at), name);
                return;
            }
        }
        let problem = match read(path, HEAD) {
            Read::Failed(why) => Some(unopened(&why, CODEX)),
            Read::Text { text, cut } if said.is_none() => {
                head_front(&text, cut).and_then(|front| definition_problem(&front, CODEX))
            }
            _ => None,
        };
        if let Some(problem) = problem {
            self.named(kind, path, problem, false, name);
        }
    }
}

/// Codex's parts that don't load: by what it said where that still stands, else by Althar's own reading.
fn codex_parts(theirs: &Computer, heard: Option<&CodexHeard>, now: &str) -> Vec<Part> {
    let home = home_of(theirs, "CODEX_HOME", ".codex");
    let mut found = Found {
        theirs,
        agent: SyncedAgent::Codex,
        now,
        parts: Vec::new(),
    };
    found.config(&home.join("config.toml"), heard);
    // Where Codex reads the person's own skills from.
    let agents = join(theirs.system, &[&theirs.home, ".agents", "skills"]);
    let mut seen: Vec<PathBuf> = Vec::new();
    for folder in [agents.into(), home.join("skills")] {
        for (name, path) in skills_in(&folder) {
            let file = real_of(&path);
            if !seen.contains(&file) {
                found.codex_skill(&name, &path, &file, heard);
                seen.push(file);
            }
        }
    }
    found.parts
}

/// Each part of the person's own setup that doesn't load, Claude Code's first: what the agents last said, where it still
/// stands, and Althar's own reading of each file. Never runs a command; never on a thread that answers.
pub fn scan(theirs: &Computer, kept: &SetupRecord, now: &str) -> Vec<Part> {
    let claude = kept.claude_said.as_ref();
    let claude = claude.filter(|said| fresh(&said.at, now, KEPT_FOR));
    let codex = kept.codex_said.as_ref();
    let codex = codex.filter(|said| fresh(&said.at, now, KEPT_FOR));
    let mut parts = claude_parts(theirs, claude, now);
    parts.extend(codex_parts(theirs, codex, now));
    parts
}
