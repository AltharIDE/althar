//! How each of the person's agents keeps its MCP servers and skills (ADR-097), as the runtime's sync, its detail and its
//! health check ask it: its keeper. Claude Code and Codex add, take out and sign in a server through their own commands;
//! OpenCode has none, so its file is edited in place. Each writes a server its own way, shows it in its file its own way,
//! and says how its servers stand in its own words. The runtime asks the keeper, never the agent's name.

mod lists;
mod writes;

use althar_kit::js::{Pattern, patterns};

use super::in_place::entry_in;
use super::spec::{ServerSpec, SyncedAgent};
use crate::json::{Fields, stringify};
use crate::paths::join;
use crate::system::Computer;

pub use lists::{
    Heard, HeardServers, HeardStatus, SignsIn, parse_claude_list, parse_codex_json,
    parse_codex_table, parse_opencode_list,
};
pub use writes::{ServerCant, as_codex_writes, claude_json, codex_args, opencode_entry};

/// How a server is written.
#[derive(Clone, Copy, Debug)]
pub enum Keeps {
    /// Through its own command: what adds one, takes one out by its name and signs one in.
    Command {
        /// Adds a server.
        add: fn(&ServerSpec) -> Vec<String>,
        /// Takes one out, by its name.
        remove: fn(&str) -> Vec<String>,
        /// Signs one in, by its name.
        login: fn(&str) -> Vec<String>,
        /// Adds one again, by its name, as its entry stood in the file (`ServerKeeper::entry`).
        again: fn(&str, &str) -> Vec<String>,
    },
    /// Into its file in place, as an entry under a key of its own.
    File {
        /// The key.
        under: &'static str,
        /// The entry.
        entry: fn(&ServerSpec) -> Fields,
        /// What the file is made from where there is none.
        fresh: &'static str,
    },
}

/// What asks an agent's command how its servers stand: its arguments, and how its answer reads.
#[derive(Clone, Copy, Debug)]
pub struct ListAsk {
    /// The command's arguments.
    pub args: &'static [&'static str],
    /// How its answer reads: none where nothing in it reads as that list.
    pub read: fn(&str) -> Option<HeardServers>,
}

/// An agent's folder of the person's skills.
#[derive(Clone, Copy, Debug)]
pub struct SkillsFolder {
    /// As the person names it.
    pub named: &'static str,
    /// The other agents' folders it reads too: it is never linked into for them.
    pub also_reads: &'static [SyncedAgent],
    /// Whether it takes a plugin's skills, as Claude Code its own plugins'.
    pub plugins: bool,
    /// Whether it reads a repository's own `.claude/skills`.
    pub repository: bool,
    at: fn(&Computer) -> String,
}

impl SkillsFolder {
    /// Where it is on a computer.
    pub fn at(&self, computer: &Computer) -> String {
        (self.at)(computer)
    }
}

/// How one of the person's agents keeps its servers, and the skills it reads.
#[derive(Debug)]
pub struct ServerKeeper {
    /// Its name, as the person knows it.
    pub name: &'static str,
    /// Its own command, which lists its servers, and adds, takes out and signs one in where it keeps them itself.
    pub program: &'static str,
    /// The agent whose command that is, in the registry: where its sessions find it, its own command is run from.
    pub agent: &'static str,
    /// Its file of servers, as the person names it where it is in its usual place.
    pub file: &'static str,
    /// How a server is written.
    pub keeps: Keeps,
    /// How its servers stand, by what its command says: each ask in order, the next only where the one before was refused
    /// in words `older` knows.
    pub asks: &'static [ListAsk],
    /// Its folder of the person's skills.
    pub skills: SkillsFolder,
    entry: fn(&str, &str) -> Option<String>,
    cant: Option<fn(&ServerSpec) -> Option<ServerCant>>,
    writes: Option<fn(&ServerSpec) -> ServerSpec>,
    lines: fn(&ServerSpec) -> Vec<String>,
    older: Option<fn() -> &'static Pattern>,
}

impl ServerKeeper {
    /// Why a server can't go to it in the way it is set up, where it refuses some ways (Codex's).
    pub fn cant(&self, spec: &ServerSpec) -> Option<ServerCant> {
        self.cant.and_then(|cant| cant(spec))
    }

    /// What its own command leaves in its file of a server it is given, where that differs from the server (Codex's).
    pub fn writes(&self, spec: &ServerSpec) -> Option<ServerSpec> {
        self.writes.map(|writes| writes(spec))
    }

    /// A server's entry as it stands in its file, to be put back as it was: none where it isn't there, or where its own
    /// command can't write all that it says.
    pub fn entry(&self, path: &str, name: &str) -> Option<String> {
        (self.entry)(&super::files::read(path)?, name)
    }

    /// A server's entry in its file, a line at a time, as Settings shows it beside the file's name.
    pub fn lines(&self, spec: &ServerSpec) -> Vec<String> {
        (self.lines)(spec)
    }

    /// Whether what its command said refusing to list is what an older version says of an ask it doesn't know.
    pub fn is_older(&self, said: &str) -> bool {
        self.older.is_some_and(|older| older().test(said))
    }
}

patterns! {
    OLDER_CODEX = any_case(r"--json|unexpected argument|unrecognized|unknown (option|argument|flag)");
}

fn words<const N: usize>(words: [&str; N]) -> Vec<String> {
    words.map(str::to_owned).into()
}

fn claude_add(spec: &ServerSpec) -> Vec<String> {
    let entry = stringify(&claude_json(spec).into());
    words(["mcp", "add-json", "--scope", "user", &spec.name, &entry])
}

fn login(server: &str) -> Vec<String> {
    words(["mcp", "login", server])
}

const LISTED: &[&str] = &["mcp", "list"];

static CLAUDE: ServerKeeper = ServerKeeper {
    name: "Claude Code",
    program: "claude",
    agent: "claude-code",
    file: "~/.claude.json",
    // Never into `~/.claude.json` by hand, which Claude Code rewrites all the time: its user scope, through its command.
    keeps: Keeps::Command {
        add: claude_add,
        remove: |name| words(["mcp", "remove", "--scope", "user", name]),
        login,
        again: |name, entry| words(["mcp", "add-json", "--scope", "user", name, entry]),
    },
    asks: &[ListAsk {
        args: LISTED,
        read: parse_claude_list,
    }],
    skills: SkillsFolder {
        named: "~/.claude/skills",
        also_reads: &[],
        plugins: true,
        repository: true,
        at: |computer| join(computer.system, &[&computer.home, ".claude", "skills"]),
    },
    entry: writes::claude_entry_in,
    cant: None,
    writes: None,
    lines: writes::claude_lines,
    older: None,
};

static CODEX: ServerKeeper = ServerKeeper {
    name: "Codex",
    program: "codex",
    agent: "codex",
    file: "~/.codex/config.toml",
    keeps: Keeps::Command {
        add: codex_args,
        remove: |name| words(["mcp", "remove", name]),
        login,
        again: writes::codex_again,
    },
    asks: &[
        ListAsk {
            args: &["mcp", "list", "--json"],
            read: lists::parse_codex,
        },
        // An older Codex refuses `--json`: its table says the sign-ins too.
        ListAsk {
            args: LISTED,
            read: parse_codex_table,
        },
    ],
    skills: SkillsFolder {
        named: "~/.agents/skills",
        also_reads: &[],
        plugins: false,
        repository: false,
        at: |computer| join(computer.system, &[&computer.home, ".agents", "skills"]),
    },
    entry: writes::codex_entry_in,
    cant: Some(writes::codex_cant),
    writes: Some(as_codex_writes),
    lines: writes::codex_lines,
    older: Some(|| &OLDER_CODEX),
};

static OPENCODE: ServerKeeper = ServerKeeper {
    name: "OpenCode",
    program: "opencode",
    agent: "opencode",
    file: "~/.config/opencode/opencode.json",
    // No command for it: its JSON is edited in place, comments kept (`edit_in_place`).
    keeps: Keeps::File {
        under: "mcp",
        entry: opencode_entry,
        fresh: "{\n  \"$schema\": \"https://opencode.ai/config.json\"\n}\n",
    },
    asks: &[ListAsk {
        args: LISTED,
        read: parse_opencode_list,
    }],
    skills: SkillsFolder {
        named: "~/.config/opencode/skills",
        also_reads: &[SyncedAgent::Claude, SyncedAgent::Codex],
        plugins: false,
        repository: true,
        at: |computer| {
            let config = match computer.env.said("XDG_CONFIG_HOME") {
                Some(config) => config.to_owned(),
                None => join(computer.system, &[&computer.home, ".config"]),
            };
            join(computer.system, &[&config, "opencode", "skills"])
        },
    },
    entry: |text, name| entry_in(text, "mcp", name).map(str::to_owned),
    cant: None,
    writes: None,
    lines: writes::opencode_lines,
    older: None,
};

/// How one of the person's agents keeps its servers.
pub fn keeper_of(agent: SyncedAgent) -> &'static ServerKeeper {
    match agent {
        SyncedAgent::Claude => &CLAUDE,
        SyncedAgent::Codex => &CODEX,
        SyncedAgent::OpenCode => &OPENCODE,
    }
}
